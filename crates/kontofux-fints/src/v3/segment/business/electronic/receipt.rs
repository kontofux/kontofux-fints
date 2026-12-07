//! Empfangsquittung: HKQTG and HIQTGS in version 1 (Messages C.9.4).
//!
//! The acknowledgement "bezieht sich immer auf die unmittelbar
//! vorangegangene Kreditinstitutsantwortnachricht innerhalb eines
//! Dialoges": it goes into the message right after the answer that
//! delivered the statement, in the same dialog. The bank answers with
//! return codes only.

use crate::types::SegmentId;
use crate::v3::segment::Family;
use crate::v3::segment::element::Bytes;

crate::segment! {
    /// Empfangsquittung, version 1: Messages C.9.4.
    pub struct HkqtgV1: "HKQTG" version 1, Request {
        /// Quittungscode (`bin ..`, C): M if the bank sent one, N otherwise.
        receipt_code: Option<Bytes> [C],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Empfangsquittung Parameter, version 1: Messages C.9.4.
    /// "Geschäftsvorfallspezifische Parameter existieren nicht."
    HiqtgsV1: "HIQTGS" version 1
}

/// HKQTG, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkqtg {
    /// Version 1.
    V1(HkqtgV1),
}

impl Family for Hkqtg {
    const ID: SegmentId = SegmentId::from_static("HKQTG");
    const IMPLEMENTED: &'static [u16] = &[1];
}
