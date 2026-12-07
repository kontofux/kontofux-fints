//! TAN-Medium an- bzw. ummelden (HKTAU 3, HITAUS 3, PINTAN C.3.2) and
//! TAN-Generator Synchronisierung (HKTSY, HITSYS 1, PINTAN C.3.3).
//!
//! Both are protocol steps around a TAN generator in which the user only
//! types values: the card number, and the counter (ATC) and a TAN the
//! generator shows. No reader is attached. Both carry a TAN in the segment
//! itself, so they are written by hand: the TAN is a [`Tan`], erased on
//! drop and never printed.
//!
//! # Versions the specification states two ways
//!
//! The chapter of HKTAU 3 calls its parameter segment "HITAUS
//! Segmentversion 2" with the parameter group in version 3 (PINTAN C.3.2
//! c); the segment overview lists "TAN-Medium an- bzw. ummelden Parameter
//! HITAUS 3" as the partner of HKTAU 3 (PINTAN F.1, rows 50 and 53), and
//! HITAUS 2 as that of the older "TAN-Generator an- bzw. ummelden". The
//! overview's pairing is implemented: HITAUS 3 with the group version 3.
//!
//! # Where the TAN of HKTSY goes
//!
//! PINTAN C.3.3 says the TAN "wird zusammen mit der PIN im Sicherheitskopf
//! übertragen", while its table has the TAN as a mandatory element of
//! HKTSY. The table is implemented: the TAN is the value the generator
//! shows for the synchronisation, data of the order, not the
//! authentication of a two-step method (which goes into the signature tail
//! only with HKTAN process 2, PINTAN B.4.2.1.1).

use std::fmt;

use super::media::TanMediumClass;
use crate::types::{Date, SegmentId, Tan};
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::{Reader, Slot, UNBOUNDED, Violation};
use crate::v3::segment::group::Kti;
use crate::v3::segment::{DecodeCx, EncodeError, Role, Segment, SegmentError, SegmentWriter};
use crate::v3::wire::RawSegment;

/// The longest TAN (`an ..99`, PINTAN C.3.2 a, C.3.3 a).
const TAN_MAX: usize = 99;

/// Reads an optional TAN straight into a [`Tan`], so that the text is not
/// copied on the way.
pub(super) fn read_tan(reader: &mut Reader<'_, '_>) -> Result<Option<Tan>, SegmentError> {
    Ok(reader.secret_text(TAN_MAX)?.map(Tan::new))
}

/// Writes an optional TAN, or skips its position.
pub(super) fn write_tan(tan: Option<&Tan>, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
    match tan {
        Some(tan) => writer.secret_text(tan.expose(), TAN_MAX),
        None => writer.skip(),
    }
}

/// Refuses a segment that is not `S`.
pub(super) fn check_head<S: Segment>(raw: &RawSegment<'_, '_>) -> Result<(), SegmentError> {
    if raw.head().id == S::ID && raw.head().version == S::VERSION { Ok(()) } else { Err(SegmentError::WrongSegment) }
}

/// Kartennummer, Kartenfolgenummer (`id`, PINTAN D).
pub type CardId = An<30>;

/// TAN-Medium an- bzw. ummelden, version 3: PINTAN C.3.2 a.
///
/// Written by hand rather than with [`segment!`](crate::segment): the TAN
/// is a secret, neither cloned nor compared.
pub struct HktauV3 {
    /// TAN-Medium-Klasse (`code 1`, M).
    pub class: TanMediumClass,
    /// Kartennummer (`id`, C): M for class `G`, N otherwise.
    pub card_number: Option<CardId>,
    /// Kartenfolgenummer (`id`, C): M for class `G` with "Eingabe
    /// Kartenfolgenummer J/N" (BPD) = `J`, N otherwise.
    pub card_sequence: Option<CardId>,
    /// Kartenart (`num ..2`, C): O for class `G` with "Eingabe Kartenart
    /// zulässig" (BPD) = `J`, N otherwise.
    pub card_kind: Option<Num<2>>,
    /// Kontoverbindung international Auftraggeber (`kti`, C): M for class
    /// `G` with "Kontoverbindung erforderlich" (BPD) = `J`, O otherwise.
    pub account: Option<Kti>,
    /// gültig ab (`dat`, C): O for class `G`, N otherwise.
    pub valid_from: Option<Date>,
    /// gültig bis (`dat`, C): O for class `G`, N otherwise; "JJMM" of the
    /// card as a date, `9912` as `19991231`.
    pub valid_until: Option<Date>,
    /// ICCSN (`num ..19`, C): O for class `G`, N otherwise.
    pub iccsn: Option<Num<19>>,
    /// TAN-Listennummer (`an ..20`, C): for class `L`.
    pub list_number: Option<An<20>>,
    /// ATC (`num ..5`, C): M for class `G` with "Eingabe von ATC und TAN
    /// erforderlich" (BPD) = `J`, N otherwise.
    pub atc: Option<Num<5>>,
    /// TAN (`an ..99`, C): as the ATC.
    pub tan: Option<Tan>,
}

impl fmt::Debug for HktauV3 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HktauV3")
            .field("class", &self.class)
            .field("card_number", &self.card_number.as_ref().map(|_| "<personal>"))
            .field("card_sequence", &self.card_sequence)
            .field("card_kind", &self.card_kind)
            .field("account", &self.account.as_ref().map(|_| "<personal>"))
            .field("valid_from", &self.valid_from)
            .field("valid_until", &self.valid_until)
            .field("iccsn", &self.iccsn.as_ref().map(|_| "<personal>"))
            .field("list_number", &self.list_number)
            .field("atc", &self.atc)
            .field("tan", &self.tan.as_ref().map(|_| "<secret>"))
            .finish()
    }
}

#[cfg(test)]
impl crate::v3::segment::canary::Canary for HktauV3 {
    fn canary() -> Self {
        use crate::v3::segment::canary::Canary;
        Self {
            class: Canary::canary(),
            card_number: Canary::canary(),
            card_sequence: Canary::canary(),
            card_kind: Canary::canary(),
            account: Canary::canary(),
            valid_from: Canary::canary(),
            valid_until: Canary::canary(),
            iccsn: Canary::canary(),
            list_number: Canary::canary(),
            atc: Canary::canary(),
            tan: Some(Tan::new("\u{a7}".repeat(6))),
        }
    }
}

impl Segment for HktauV3 {
    const ID: SegmentId = SegmentId::from_static("HKTAU");
    const VERSION: u16 = 3;
    const ROLE: Role = Role::Request;

    fn decode(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        check_head::<Self>(raw)?;
        let reader = &mut Reader::new(*raw, cx, Self::ROLE);
        reader.field("class");
        let class = Slot::take(reader, UNBOUNDED, true)?;
        reader.field("card_number");
        let card_number = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("card_sequence");
        let card_sequence = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("card_kind");
        let card_kind = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("account");
        let account = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("valid_from");
        let valid_from = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("valid_until");
        let valid_until = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("iccsn");
        let iccsn = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("list_number");
        let list_number = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("atc");
        let atc = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("tan");
        let tan = read_tan(reader)?;
        reader.finish()?;
        let value = Self {
            class,
            card_number,
            card_sequence,
            card_kind,
            account,
            valid_from,
            valid_until,
            iccsn,
            list_number,
            atc,
            tan,
        };
        value.rules().map_err(Violation::to_segment_error)?;
        Ok(value)
    }

    fn encode(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        self.rules().map_err(Violation::to_encode_error)?;
        writer.field("class");
        Slot::write(&self.class, writer, UNBOUNDED, true)?;
        writer.field("card_number");
        Slot::write(&self.card_number, writer, UNBOUNDED, false)?;
        writer.field("card_sequence");
        Slot::write(&self.card_sequence, writer, UNBOUNDED, false)?;
        writer.field("card_kind");
        Slot::write(&self.card_kind, writer, UNBOUNDED, false)?;
        writer.field("account");
        Slot::write(&self.account, writer, UNBOUNDED, false)?;
        writer.field("valid_from");
        Slot::write(&self.valid_from, writer, UNBOUNDED, false)?;
        writer.field("valid_until");
        Slot::write(&self.valid_until, writer, UNBOUNDED, false)?;
        writer.field("iccsn");
        Slot::write(&self.iccsn, writer, UNBOUNDED, false)?;
        writer.field("list_number");
        Slot::write(&self.list_number, writer, UNBOUNDED, false)?;
        writer.field("atc");
        Slot::write(&self.atc, writer, UNBOUNDED, false)?;
        writer.field("tan");
        write_tan(self.tan.as_ref(), writer)
    }
}

impl HktauV3 {
    /// The rules of the table that depend on the medium class alone
    /// [PINTAN C.3.2 a)]: the card's elements are for a generator (`G`)
    /// only, the card number is mandatory for it; the list number is for a
    /// TAN list (`L`) only. The rules that depend on the BPD are the
    /// operation's.
    fn rules(&self) -> Result<(), Violation> {
        if self.class == TanMediumClass::Generator {
            if self.card_number.is_none() {
                return Err(Violation::missing("card_number"));
            }
        } else if let Some((field, _)) = self.card_elements().into_iter().find(|(_, present)| *present) {
            return Err(Violation::not_allowed(field));
        }
        if self.class != TanMediumClass::List && self.list_number.is_some() {
            return Err(Violation::not_allowed("list_number"));
        }
        Ok(())
    }

    /// The elements that belong to a generator's card, and whether each is
    /// present.
    fn card_elements(&self) -> [(&'static str, bool); 8] {
        [
            ("card_number", self.card_number.is_some()),
            ("card_sequence", self.card_sequence.is_some()),
            ("card_kind", self.card_kind.is_some()),
            ("valid_from", self.valid_from.is_some()),
            ("valid_until", self.valid_until.is_some()),
            ("iccsn", self.iccsn.is_some()),
            ("atc", self.atc.is_some()),
            ("tan", self.tan.is_some()),
        ]
    }
}

crate::group! {
    /// Parameter TAN-Generator an- bzw. ummelden, DEG version 3 (PINTAN D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct ActivationParameters {
        /// Eingabe TAN-Listennummer J/N (`jn`, M).
        list_number_input: bool [M],
        /// Eingabe Kartenfolgenummer J/N (`jn`, M).
        card_sequence_input: bool [M],
        /// Eingabe von ATC und TAN erforderlich (`jn`, M).
        atc_and_tan_required: bool [M],
        /// Eingabe Kartenart zulässig (`jn`, M).
        card_kind_allowed: bool [M],
        /// Kontoverbindung erforderlich (`jn`, M).
        account_required: bool [M],
        /// Zulässige Kartenart (`num ..2`, C, 0 to 99): M if "Eingabe
        /// Kartenart zulässig" = `J`, N otherwise.
        card_kinds: Vec<Num<2>> [C *99],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Medium an- bzw. ummelden Parameter, version 3: PINTAN C.3.2 c
    /// and F.1 (see the module documentation for the version).
    HitausV3: "HITAUS" version 3, ActivationParameters
}

/// TAN-Generator Synchronisierung, version 1: PINTAN C.3.3 a.
///
/// Written by hand rather than with [`segment!`](crate::segment): the TAN
/// is a secret, neither cloned nor compared.
pub struct HktsyV1 {
    /// ATC (`num ..5`, M): the counter the generator shows.
    pub atc: Num<5>,
    /// TAN (`an ..99`, M): the TAN the generator shows with that counter.
    pub tan: Tan,
    /// Kartennummer (`id`, C): M if "Eingabe der Kartennummer J/N" (BPD) =
    /// `J`, N otherwise.
    pub card_number: Option<CardId>,
    /// Kartenfolgenummer (`id`, C): M if "Eingabe der Kartenfolgenummer
    /// J/N" (BPD) = `J`, N otherwise.
    pub card_sequence: Option<CardId>,
}

impl fmt::Debug for HktsyV1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HktsyV1")
            .field("atc", &self.atc)
            .field("tan", &"<secret>")
            .field("card_number", &self.card_number.as_ref().map(|_| "<personal>"))
            .field("card_sequence", &self.card_sequence)
            .finish()
    }
}

#[cfg(test)]
impl crate::v3::segment::canary::Canary for HktsyV1 {
    fn canary() -> Self {
        use crate::v3::segment::canary::Canary;
        Self {
            atc: Canary::canary(),
            tan: Tan::new("\u{a7}".repeat(6)),
            card_number: Canary::canary(),
            card_sequence: Canary::canary(),
        }
    }
}

impl Segment for HktsyV1 {
    const ID: SegmentId = SegmentId::from_static("HKTSY");
    const VERSION: u16 = 1;
    const ROLE: Role = Role::Request;

    fn decode(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        check_head::<Self>(raw)?;
        let reader = &mut Reader::new(*raw, cx, Self::ROLE);
        reader.field("atc");
        let atc = Slot::take(reader, UNBOUNDED, true)?;
        reader.field("tan");
        let tan = read_tan(reader)?.ok_or_else(|| reader.missing())?;
        reader.field("card_number");
        let card_number = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("card_sequence");
        let card_sequence = Slot::take(reader, UNBOUNDED, false)?;
        reader.finish()?;
        Ok(Self { atc, tan, card_number, card_sequence })
    }

    fn encode(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.field("atc");
        Slot::write(&self.atc, writer, UNBOUNDED, true)?;
        writer.field("tan");
        write_tan(Some(&self.tan), writer)?;
        writer.field("card_number");
        Slot::write(&self.card_number, writer, UNBOUNDED, false)?;
        writer.field("card_sequence");
        Slot::write(&self.card_sequence, writer, UNBOUNDED, false)
    }
}

crate::group! {
    /// Parameter TAN-Generator Synchronisierung, DEG version 1 (PINTAN D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct SyncParameters {
        /// Eingabe Kartennummer J/N (`jn`, M).
        card_number_input: bool [M],
        /// Eingabe Kartenfolgenummer J/N (`jn`, M).
        card_sequence_input: bool [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Generator Synchronisierung Parameter, version 1: PINTAN C.3.3 c.
    HitsysV1: "HITSYS" version 1, SyncParameters
}
