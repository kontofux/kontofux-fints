//! A customer message as the mock bank reads it: frame, envelope, the
//! signature with PIN and TAN, and the order segments.

use kontofux_fints::compat::{Conformance, Deviations};
use kontofux_fints::limits::Limits;
use kontofux_fints::security::{Opened, PinTan};
use kontofux_fints::types::{Pin, SegmentId, Tan, TanMethodId};
use kontofux_fints::v3::message::{self, Frame, Incoming};
use kontofux_fints::v3::segment::security::{HnshaV2, HnshkV4, HnvskV3, SecurityFunction, SecurityMethodCode};
use kontofux_fints::v3::segment::{DecodeCx, Segment, SegmentError};
use kontofux_fints::v3::wire::{self, RawSegment, RawValue, SegmentBuf};

use crate::bank::rah::{RahBank, envelope};

/// The signature of a message: the method of the dialog and the secrets of
/// the signature tail (PINTAN B.9).
pub(crate) struct Signature {
    pub(crate) method: TanMethodId,
    pub(crate) pin: Pin,
    pub(crate) tan: Option<Tan>,
    /// The number of `HNSHA`, which a refused PIN is reported for.
    pub(crate) tail: u16,
}

/// A customer message the bank could read.
pub(crate) struct Request<'a> {
    pub(crate) incoming: Incoming<'a>,
    pub(crate) dialog: String,
    pub(crate) number: u16,
    pub(crate) encryption: Option<HnvskV3>,
    pub(crate) signature: Option<Signature>,
    /// The RAH-10 side of a message that came in a RAH-10 envelope.
    pub(crate) rah: Option<RahRequest>,
}

/// What the bank needs of a message in a RAH-10 envelope (HBCI B.5).
pub(crate) struct RahRequest {
    /// The signature; `None` for an unsigned message (the dialog end after
    /// a first submission or a lock, HBCI B.6.2.3, B.6.2.4).
    pub(crate) signature: Option<RahSignature>,
}

/// The signature of a RAH-10 message (HBCI B.5.1, B.5.2).
pub(crate) struct RahSignature {
    /// The signature id ("Sicherheitsreferenznummer").
    pub(crate) id: u64,
    /// What the signature covers: head and data.
    pub(crate) covered: Vec<u8>,
    pub(crate) value: Vec<u8>,
}

/// A customer message as it arrived: its frame and the content of its
/// envelope. The bank opens a PIN/TAN envelope without a secret (PINTAN
/// B.9) and a RAH-10 envelope with its encryption key (HBCI B.5).
pub(crate) struct Received<'a> {
    frame: Frame<'a>,
    opened: Option<Content<'a>>,
}

/// The content of a customer message's envelope.
enum Content<'a> {
    PinTan(Opened<'a>),
    Rah(Vec<u8>),
    /// A RAH-10 envelope the bank cannot decrypt: encrypted for a key it no
    /// longer holds (HBCI B.3.1.1.3).
    Undecryptable,
}

impl<'a> Received<'a> {
    /// Reads the frame of `bytes` strictly and opens its envelope; `None`
    /// if it is not a customer message, or one in a RAH-10 envelope at a
    /// bank without RAH-10 (`rah`).
    pub(crate) fn read(bytes: &'a [u8], rah: Option<&RahBank>) -> Option<Self> {
        let mut deviations = Deviations::new();
        let frame = message::read_with(bytes, &Limits::default(), Conformance::Strict, &mut deviations).ok()?;
        if !frame.is_encrypted() {
            return Some(Self { frame, opened: None });
        }
        let head = decode::<HnvskV3>(frame.outer().segment(1)?).ok()?;
        let opened = match head.profile.method {
            SecurityMethodCode::Rah => {
                let Some(RawValue::Binary(data)) = frame.outer().segment(2)?.de(2) else { return None };
                envelope::open(rah?, &head, data).map_or(Content::Undecryptable, Content::Rah)
            }
            _ => Content::PinTan(PinTan::open_envelope(&frame).ok()?),
        };
        Some(Self { frame, opened: Some(opened) })
    }

    /// The dialog and number of a message in a RAH-10 envelope the bank
    /// cannot decrypt, to answer it with 9030.
    pub(crate) fn undecryptable(&self) -> Option<(String, u16)> {
        let Some(Content::Undecryptable) = self.opened else { return None };
        let header = self.frame.header();
        Some((header.dialog_id.as_str().to_owned(), u16::try_from(header.number.get()).ok()?))
    }

    /// The message's segments and what the bank needs of them.
    pub(crate) fn request(&self) -> Option<Request<'_>> {
        let (opened, rah) = match &self.opened {
            None => (None, false),
            Some(Content::PinTan(opened)) => (Some(opened.as_bytes()), false),
            Some(Content::Rah(content)) => (Some(content.as_slice()), true),
            Some(Content::Undecryptable) => return None,
        };
        Request::read(&self.frame, opened, rah)
    }
}

impl<'a> Request<'a> {
    /// The request in `frame`, whose envelope held `opened` (a RAH-10
    /// envelope if `rah`); `None` if it is not a customer message.
    fn read(frame: &'a Frame<'_>, opened: Option<&'a [u8]>, rah: bool) -> Option<Self> {
        let mut deviations = Deviations::new();
        let incoming = frame.contents(opened, &Limits::default(), Conformance::Strict, &mut deviations).ok()?;
        let dialog = incoming.header().dialog_id.as_str().to_owned();
        let number = u16::try_from(incoming.header().number.get()).ok()?;
        let encryption = match frame.is_encrypted() {
            true => Some(decode::<HnvskV3>(frame.outer().segment(1)?).ok()?),
            false => None,
        };
        let mut request = Self { incoming, dialog, number, encryption, signature: None, rah: None };
        if rah {
            request.rah = Some(RahRequest { signature: request.read_rah_signature() });
        } else {
            request.signature = request.read_signature();
        }
        Some(request)
    }

    /// The RAH-10 signature: head first, tail last, covering everything
    /// from the head up to the tail (HBCI B.5).
    fn read_rah_signature(&self) -> Option<RahSignature> {
        let segments: Vec<_> = self.incoming.segments().collect();
        let (first, rest) = segments.split_first()?;
        let (last, middle) = rest.split_last()?;
        let head = decode::<HnshkV4>(*first).ok()?;
        let tail = decode::<HnshaV2>(*last).ok()?;
        if head.control_reference != tail.control_reference {
            return None;
        }
        let mut covered = first.as_bytes().to_vec();
        middle.iter().for_each(|segment| covered.extend_from_slice(segment.as_bytes()));
        Some(RahSignature { id: head.reference_number.get(), covered, value: tail.validation?.as_bytes().to_vec() })
    }

    fn read_signature(&self) -> Option<Signature> {
        let head = decode::<HnshkV4>(self.find(HnshkV4::ID)?).ok()?;
        let tail_raw = self.find(HnshaV2::ID)?;
        let tail_number = tail_raw.head().number;
        let tail = decode::<HnshaV2>(tail_raw).ok()?;
        let SecurityFunction::PinTan(method) = head.function else { return None };
        let signature = tail.user_signature?;
        Some(Signature { method, pin: signature.pin, tan: signature.tan, tail: tail_number })
    }

    /// Whether the message opens a dialog (dialog id `0`).
    pub(crate) fn opens_dialog(&self) -> bool {
        self.dialog == "0"
    }

    /// The first segment with this id.
    pub(crate) fn find(&self, id: SegmentId) -> Option<RawSegment<'_, 'a>> {
        self.incoming.segments().find(|segment| segment.head().id == id)
    }

    /// The order segments: everything but the signature.
    pub(crate) fn orders(&self) -> impl Iterator<Item = RawSegment<'_, 'a>> {
        self.incoming.segments().filter(|segment| ![HnshkV4::ID, HnshaV2::ID].contains(&segment.head().id))
    }

    /// The ids of the order segments, for the ledger.
    pub(crate) fn ids(&self) -> Vec<SegmentId> {
        self.orders().map(|segment| segment.head().id).collect()
    }
}

/// Runs `read` on a stored segment.
pub(crate) fn with_segment<T>(segment: &SegmentBuf, read: impl FnOnce(&RawSegment<'_, '_>) -> T) -> Option<T> {
    let mut deviations = Deviations::new();
    let message = wire::parse(segment.as_bytes(), &Limits::default(), &mut deviations).ok()?;
    let raw = message.segment(0)?;
    Some(read(&raw))
}

/// Decodes one segment of a customer message strictly.
pub(crate) fn decode<S: Segment>(raw: RawSegment<'_, '_>) -> Result<S, SegmentError> {
    let mut deviations = Deviations::new();
    S::decode(&raw, &mut DecodeCx::new(Conformance::Strict, &mut deviations))
}
