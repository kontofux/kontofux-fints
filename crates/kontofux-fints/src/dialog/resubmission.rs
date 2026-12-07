//! What a payee challenge holds for the engine: the order as it was first
//! sent and the next step of the Verification of Payee, and their persisted
//! form inside a persisted challenge [VOP C.10.7.1, E.8.1].
//!
//! The order is kept as its encoded segments: confirming a result resubmits
//! the *identical* order, only renumbered, together with `HKVPA` [VOP
//! C.10.7.1.2: "Die ursprüngliche pain-Nachricht muss dabei erneut
//! eingereicht werden"].

use super::plan::Part;
use crate::compat::Deviations;
use crate::persist::{self, Fields, Found, Section};
use crate::state::StateError;
use crate::types::{SegmentId, SepaDescriptor, TanMediumName, Touchdown};
use crate::v3::segment::EncodeError;
use crate::v3::wire::{self, SegmentBuf, Writer};

/// The `HKTAN` an order was sent with: its version and TAN medium.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OrderTan {
    pub(crate) version: u16,
    pub(crate) medium: Option<TanMediumName>,
}

/// What follows a Verification of Payee result that needs the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VopStep {
    /// The user confirms: `HKVPA` with the VoP-ID, the order and a new
    /// `HKTAN` [VOP E.8.1 (4)].
    Confirm {
        /// "VOP-ID" of `HIVPP` [VOP C.10.7.1.2].
        vop_id: Vec<u8>,
    },
    /// The result is still being computed: `HKVPP` alone, with the polling
    /// id and the touchdown point the bank gave [VOP C.10.7.1.1
    /// "Belegungsrichtlinien", E.8.1 (6)].
    Poll {
        /// "Unterstützte Payment Status Reports" of the first `HKVPP`.
        reports: Vec<SepaDescriptor>,
        polling_id: Option<Vec<u8>>,
        touchdown: Option<Touchdown>,
    },
}

/// An order that waits for the user's decision on a Verification of Payee,
/// or for the bank's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resubmission {
    /// The order segment a strong customer authentication refers to.
    pub(crate) authorised: SegmentId,
    /// The order's segments as first sent.
    pub(crate) order: Vec<SegmentBuf>,
    /// The order's `HKTAN`, `None` for an order sent without one.
    pub(crate) tan: Option<OrderTan>,
    pub(crate) step: VopStep,
}

/// A segment sent before, written again at another number: everything after
/// the segment head is kept byte for byte.
pub(crate) struct Renumbered(pub(crate) SegmentBuf);

impl Part for Renumbered {
    fn write(&self, writer: &mut Writer, number: u16) -> Result<(), EncodeError> {
        let bytes = self.0.as_bytes();
        let head = self.0.head();
        // The head holds only letters, digits and colons (Formals B.3.1): it
        // ends at the first `+` or at the terminator.
        let end = bytes.iter().position(|byte| matches!(byte, b'+' | b'\'')).unwrap_or(bytes.len());
        let rest = bytes.get(end..).ok_or(EncodeError::Invalid { field: "segment" })?;
        writer.raw_segments(format!("{}:{number}:{}", head.id.as_str(), head.version).as_bytes())?;
        writer.raw_segments(rest)?;
        Ok(())
    }
}

const AUTHORISED: u16 = 1;
const ORDER: u16 = 2;
const TAN_VERSION: u16 = 3;
const TAN_MEDIUM: u16 = 4;
const STEP: u16 = 5;
const VOP_ID: u16 = 6;
const REPORTS: u16 = 7;
const POLLING_ID: u16 = 8;
const TOUCHDOWN: u16 = 9;

impl Resubmission {
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut fields = Fields::new();
        let order = self.order.iter().flat_map(|segment| segment.as_bytes().iter().copied()).collect();
        fields.text(AUTHORISED, self.authorised.as_str()).bytes(ORDER, order);
        if let Some(tan) = &self.tan {
            fields.number(TAN_VERSION, u64::from(tan.version));
            if let Some(medium) = &tan.medium {
                fields.text(TAN_MEDIUM, medium.as_str());
            }
        }
        match &self.step {
            VopStep::Confirm { vop_id } => {
                fields.text(STEP, "C").bytes(VOP_ID, vop_id.clone());
            }
            VopStep::Poll { reports, polling_id, touchdown } => {
                let reports: Vec<Section> = reports
                    .iter()
                    .map(|report| Section { tag: 1, bytes: report.as_str().as_bytes().to_vec() })
                    .collect();
                let mut listed = Vec::new();
                persist::write_sections(&mut listed, &reports);
                fields.text(STEP, "P").bytes(REPORTS, listed);
                if let Some(polling_id) = polling_id {
                    fields.bytes(POLLING_ID, polling_id.clone());
                }
                if let Some(touchdown) = touchdown {
                    fields.text(TOUCHDOWN, touchdown.as_str());
                }
            }
        }
        fields.finish()
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        let found = Found::read(bytes)?;
        let corrupt = |_: crate::types::InvalidValue| StateError::Corrupt;
        let tan = match found.number(TAN_VERSION)? {
            Some(version) => Some(OrderTan {
                version: u16::try_from(version).map_err(|_| StateError::Corrupt)?,
                medium: found
                    .text(TAN_MEDIUM)?
                    .map(|medium| TanMediumName::new(&medium))
                    .transpose()
                    .map_err(corrupt)?,
            }),
            None => None,
        };
        Ok(Self {
            authorised: SegmentId::new(&found.required_text(AUTHORISED)?).map_err(corrupt)?,
            order: segments(found.bytes(ORDER)?.ok_or(StateError::Corrupt)?)?,
            tan,
            step: step(&found)?,
        })
    }
}

fn step(found: &Found) -> Result<VopStep, StateError> {
    let corrupt = |_: crate::types::InvalidValue| StateError::Corrupt;
    match found.required_text(STEP)?.as_str() {
        "C" => Ok(VopStep::Confirm { vop_id: found.bytes(VOP_ID)?.ok_or(StateError::Corrupt)?.to_vec() }),
        "P" => {
            let listed = persist::read_sections(found.bytes(REPORTS)?.ok_or(StateError::Corrupt)?)?;
            let reports = listed
                .iter()
                .map(|section| {
                    let text = std::str::from_utf8(&section.bytes).map_err(|_| StateError::Corrupt)?;
                    SepaDescriptor::new(text).map_err(corrupt)
                })
                .collect::<Result<_, _>>()?;
            Ok(VopStep::Poll {
                reports,
                polling_id: found.bytes(POLLING_ID)?.map(<[u8]>::to_vec),
                touchdown: found
                    .text(TOUCHDOWN)?
                    .map(|touchdown| Touchdown::new(&touchdown))
                    .transpose()
                    .map_err(corrupt)?,
            })
        }
        _ => Err(StateError::Corrupt),
    }
}

/// The order segments, parsed again as untrusted input within the bounds of
/// persisted values ([`persist::limits`]).
fn segments(bytes: &[u8]) -> Result<Vec<SegmentBuf>, StateError> {
    let message = wire::parse(bytes, &persist::limits(), &mut Deviations::new()).map_err(|_| StateError::Corrupt)?;
    let segments: Vec<SegmentBuf> = message.segments().map(|segment| segment.to_owned_segment()).collect();
    if segments.is_empty() { Err(StateError::Corrupt) } else { Ok(segments) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Limits;

    fn order() -> SegmentBuf {
        SegmentBuf::new(b"HKCCS:4:1+DE89370400440532013000+urn?:x+@3@a'b'".to_vec(), &Limits::default()).unwrap()
    }

    #[test]
    fn a_resubmitted_segment_keeps_everything_but_its_number() {
        let mut writer = Writer::new();
        Renumbered(order()).write(&mut writer, 7).unwrap();
        assert_eq!(writer.into_bytes(), b"HKCCS:7:1+DE89370400440532013000+urn?:x+@3@a'b'");
    }

    #[test]
    fn a_resubmission_round_trips_in_both_steps() {
        let confirm = Resubmission {
            authorised: SegmentId::from_static("HKCCS"),
            order: vec![order()],
            tan: Some(OrderTan { version: 7, medium: Some(TanMediumName::new("Handy").unwrap()) }),
            step: VopStep::Confirm { vop_id: b"VOP@ID".to_vec() },
        };
        assert_eq!(Resubmission::from_bytes(&confirm.to_bytes()).unwrap(), confirm);
        let poll = Resubmission {
            tan: None,
            step: VopStep::Poll {
                reports: vec![SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.002.001.10").unwrap()],
                polling_id: Some(b"POLL1".to_vec()),
                touchdown: Some(Touchdown::new("T-1").unwrap()),
            },
            ..confirm
        };
        assert_eq!(Resubmission::from_bytes(&poll.to_bytes()).unwrap(), poll);
    }

    #[test]
    fn an_order_beyond_the_default_limits_loads_again() {
        // Kept segments are read within the bounds of what is
        // persisted, not the defaults for a bank message: an order accepted
        // under larger limits must not become unloadable.
        let segments = Limits::default().max_segments() + 1;
        let many = (0..segments).map(|number| format!("HKCCS:{}:1+X'", number % 999 + 1)).collect::<String>();
        let order = wire::parse(many.as_bytes(), &persist::limits(), &mut Deviations::new()).unwrap();
        let resubmission = Resubmission {
            authorised: SegmentId::from_static("HKCCS"),
            order: order.segments().map(|segment| segment.to_owned_segment()).collect(),
            tan: None,
            step: VopStep::Confirm { vop_id: b"VOP@ID".to_vec() },
        };
        assert_eq!(Resubmission::from_bytes(&resubmission.to_bytes()).unwrap().order.len(), segments);
    }

    #[test]
    fn a_resubmission_without_its_order_is_corrupt() {
        let bytes = Fields::new().text(AUTHORISED, "HKCCS").text(STEP, "C").bytes(VOP_ID, b"X".to_vec()).finish();
        assert_eq!(Resubmission::from_bytes(&bytes), Err(StateError::Corrupt));
    }
}
