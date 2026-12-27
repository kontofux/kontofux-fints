//! Vormerkposten anfordern: HKVMK, HIVMK and HIVMKS in version 1 (Messages
//! C.2.1.1.5): the transactions of an account that are not booked yet,
//! asked for on their own.
//!
//! The items travel as an MT 942 in transparent binary data (`bin`), like
//! "Nicht gebuchte Umsätze" of HIKAZ. This layer never interprets them;
//! `kontofux-fints-formats` parses them.
//!
//! # Versions
//!
//! Version 1 is the only one the 2022 document defines (Messages E, "446
//! Vormerkposten anfordern" to 448). Its account is a `ktv`: there is no
//! SEPA version with a `kti`.
//!
//! # Rules the codec enforces
//!
//! Maximale Anzahl Einträge is greater than 0. The conditions that depend on
//! the BPD or the dialog ("Alle Konten" and Maximale Anzahl Einträge only
//! where HIVMKS allows them, Aufsetzpunkt only after a 3040 of the same
//! dialog) are the engine's.

use crate::types::{SegmentId, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Ktv;

crate::group! {
    /// Parameter Vormerkposten anfordern, DEG version 1 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct PendingItemsParameters {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKVMK may set
        /// "Maximale Anzahl Einträge".
        max_entries_allowed: bool [M],
        /// Alle Konten erlaubt (`jn`, M): whether HKVMK may ask for all
        /// accounts.
        all_accounts_allowed: bool [M],
    }
}

crate::segment! {
    /// Vormerkposten anfordern, version 1: Messages C.2.1.1.5.
    pub struct HkvmkV1: "HKVMK" version 1, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Vormerkposten rückmelden, version 1: Messages C.2.1.1.5. One per
    /// account; one request for one account may still bring several (the
    /// items before and after a change of the account's currency).
    pub struct HivmkV1: "HIVMK" version 1, Response {
        /// Nicht gebuchte Umsätze (`bin ..`, M): MT 942.
        pending: Bytes [M personal],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Vormerkposten anfordern Parameter, version 1: Messages C.2.1.1.5.
    HivmksV1: "HIVMKS" version 1, PendingItemsParameters
}

/// HKVMK, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkvmk {
    /// Version 1 (Messages C.2.1.1.5).
    V1(HkvmkV1),
}

impl Family for Hkvmk {
    const ID: SegmentId = SegmentId::from_static("HKVMK");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HIVMK, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hivmk {
    /// Version 1.
    V1(HivmkV1),
}

impl Family for Hivmk {
    const ID: SegmentId = SegmentId::from_static("HIVMK");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HIVMKS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hivmks {
    /// Version 1.
    V1(HivmksV1),
}

impl Family for Hivmks {
    const ID: SegmentId = SegmentId::from_static("HIVMKS");
    const IMPLEMENTED: &'static [u16] = &[1];
}
