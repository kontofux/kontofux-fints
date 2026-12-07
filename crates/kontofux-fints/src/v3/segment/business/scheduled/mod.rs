//! Terminierte SEPA-Überweisung [Messages C.10.2.2]: submitting one
//! (HKCSE, HICSE, HICSES, version 1, C.10.2.2.1, this module), changing
//! one ([`change`]: HKCSA, HICSA, HICSAS, C.10.2.2.2), listing them
//! ([`list`]: HKCSB, HICSB, HICSBS, versions 1 and 2, C.10.2.2.3) and
//! deleting one ([`change`]: HKCSL, HICSLS, C.10.2.2.4).
//!
//! Version 1 is the only version of the submission's segments in the 2022
//! document [Messages E.1 "Übersicht der Segmente", no. 88, 422, 423], so it
//! is the only one implemented.
//!
//! A scheduled transfer differs from a single transfer
//! ([`transfer`](super::transfer)) only by the future date in the
//! document's `<ReqdExctnDt>` [Messages C.10.2.2]: the segment carries no
//! date. The date must lie within the lead times of
//! [`ScheduledTransferParameters`]; a bank rejects others with 9210
//! ("Mindestzeitraum bis zum Ausführungstermin überschritten", "Datum liegt
//! zu weit in der Zukunft", …) or moves a date that is no business day
//! (3030).
//!
//! HICSE returns the bank's Auftragsidentifikation if it can give one at
//! submission; otherwise a client must list the scheduled transfers to learn
//! it before it can change or delete one [Messages C.10.2.2.1
//! "Kreditinstitutsrückmeldung"].

pub mod change;
pub mod list;

pub use self::change::{
    DeleteScheduledParameters, Hicsa, HicsaV1, Hicsas, HicsasV1, Hicsls, HicslsV1, Hkcsa, HkcsaV1, Hkcsl, HkcslV1,
};
pub use self::list::{
    Hicsb, HicsbV1, HicsbV2, Hicsbs, HicsbsV1, HicsbsV2, Hkcsb, HkcsbV1, HkcsbV2, ScheduledListParametersV1,
    ScheduledListParametersV2,
};

use super::OrderId;
use crate::types::{SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter terminierte SEPA-Überweisung einreichen (Messages D, version
    /// 1): the lead times in calendar days.
    ///
    /// "Die maximale Vorlaufzeit muss größer oder gleich der minimalen
    /// Vorlaufzeit sein" (Messages D "Maximale Vorlaufzeit"): the codec refuses
    /// to write a group with `max_lead_days < min_lead_days`
    /// ([`EncodeError::Invalid`](crate::v3::segment::EncodeError::Invalid)).
    #[derive(Clone, PartialEq, Eq)]
    pub struct ScheduledTransferParameters, check = lead_days {
        /// Minimale Vorlaufzeit (`num ..4`, M): days an order must at least be
        /// given before its execution.
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M): days an order may at most be
        /// given in advance (90: three months).
        max_lead_days: Num<4> [M],
    }
}

crate::segment! {
    /// Terminierte SEPA-Überweisung einreichen, version 1: Messages
    /// C.10.2.2.1 "Kundenauftrag".
    pub struct HkcseV1: "HKCSE" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the ordering account,
        /// with the IBAN and BIC of the document.
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): a pain.001 schema the bank lists
        /// in HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document with the
        /// execution date in `<ReqdExctnDt>`.
        document: Bytes [M personal],
    }
}

crate::segment! {
    /// Einreichung terminierter SEPA-Überweisung bestätigen, version 1:
    /// Messages C.10.2.2.1 "Kreditinstitutsrückmeldung". At most one per
    /// HKCSE.
    pub struct HicseV1: "HICSE" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, O): the id needed to change or
        /// delete the order.
        order_id: Option<OrderId> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Terminierte SEPA-Überweisung einreichen Parameter, version 1:
    /// Messages C.10.2.2.1 "Bankparameterdaten".
    HicsesV1: "HICSES" version 1, ScheduledTransferParameters
}

/// HKCSE, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkcse {
    /// Version 1.
    V1(HkcseV1),
}

impl Family for Hkcse {
    const ID: SegmentId = SegmentId::from_static("HKCSE");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICSE, all implemented versions: the answer has the version of the
/// request (Formals B.7.4).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicse {
    /// Version 1.
    V1(HicseV1),
}

impl Family for Hicse {
    const ID: SegmentId = SegmentId::from_static("HICSE");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICSES, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicses {
    /// Version 1.
    V1(HicsesV1),
}

impl Family for Hicses {
    const ID: SegmentId = SegmentId::from_static("HICSES");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// [Messages D "Maximale Vorlaufzeit"] "Die maximale Vorlaufzeit muss größer
/// oder gleich der minimalen Vorlaufzeit sein."
fn lead_days(parameters: &ScheduledTransferParameters, _: Direction) -> Result<(), Violation> {
    if parameters.max_lead_days < parameters.min_lead_days {
        return Err(Violation::invalid("max_lead_days"));
    }
    Ok(())
}
