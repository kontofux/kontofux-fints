//! Kontoumsätze/Zeitraum (camt): HKCAZ, HICAZ and HICAZS in version 1
//! (Messages C.2.3.1.1.1).
//!
//! The statements travel as camt.052 documents in transparent binary data
//! (`bin`), one document per booking day for the booked transactions
//! (Messages D "Gebuchte camt-Umsätze") and one for the pending ones. This
//! layer never interprets them; `kontofux-fints-formats` parses them.
//! Messages E.7 shows how the documents are cut at touchdown points.
//!
//! # Versions
//!
//! Version 1 is the only one the 2022 document defines (RESEARCH R 25).
//!
//! # Rules the codec enforces
//!
//! - HKCAZ names at least one camt format ("Es sind mindestens eine gültige
//!   camt.052 message laut Vorgabe der BPD einzustellen"), HICAZ carries at
//!   least one booked document and HICAZS at least one format (status M with
//!   a repetition count, Formals B.3.1).
//! - Maximale Anzahl Einträge and Speicherzeitraum are greater than 0
//!   (Formals B.6.3, Messages D).
//!
//! Which formats HKCAZ may name (those of HICAZS), "Maximale Anzahl
//! Einträge" only with "Eingabe Anzahl Einträge erlaubt" and the touchdown
//! point only after a 3040 of the same dialog are the engine's rules.

use crate::types::{Date, SegmentId, SepaDescriptor, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Kti;

/// camt-Descriptor (`an ..256`, Messages D): the URN of a camt schema, for
/// example `urn:iso:std:iso:20022:tech:xsd:camt.052.001.08`. The same format
/// as the descriptor of a pain schema.
pub type CamtDescriptor = SepaDescriptor;

crate::group! {
    /// Unterstützte camt-messages, DEG version 1 (Messages D): the camt schemas
    /// the customer product accepts, chosen from those of HICAZS (1 to 99).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CamtMessages(pub Vec<CamtDescriptor>) [M *99];
}

crate::group! {
    /// Gebuchte camt-Umsätze, DEG version 1 (Messages D): one camt.052 document
    /// per booking day (`bin ..`, at least one). A document that spans several
    /// days is accepted as well.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct BookedCamt(pub Vec<Bytes>) [M];
}

crate::group! {
    /// Parameter Kontoumsätze/Zeitraum camt, DEG version 1 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct CamtStatementParameters {
        /// Speicherzeitraum (`num ..4`, M, > 0): for how many days back the
        /// bank keeps transactions.
        retention_days: Num<4> [M nonzero],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Alle Konten erlaubt (`jn`, M).
        all_accounts_allowed: bool [M],
        /// Unterstützte camt-Datenformate (`an ..256`, M, up to 99).
        formats: Vec<CamtDescriptor> [M *99],
    }
}

crate::segment! {
    /// Kontoumsätze anfordern/Zeitraum camt, version 1: Messages
    /// C.2.3.1.1.1.
    pub struct HkcazV1: "HKCAZ" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Unterstützte camt-messages (DEG, M): formats allowed by the BPD.
        formats: CamtMessages [M],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Von Datum (`dat`, O).
        from: Option<Date> [O],
        /// Bis Datum (`dat`, O).
        to: Option<Date> [O],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Kontoumsätze rückmelden/Zeitraum camt, version 1: Messages
    /// C.2.3.1.1.1.
    pub struct HicazV1: "HICAZ" version 1, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// camt-Descriptor (`an ..256`, M): the schema of the documents.
        descriptor: CamtDescriptor [M],
        /// Gebuchte camt-Umsätze (DEG, M).
        booked: BookedCamt [M personal],
        /// Nicht gebuchte camt-Umsätze (`bin ..`, O): one camt.052 document.
        pending: Option<Bytes> [O personal],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Kontoumsätze/Zeitraum camt Parameter, version 1: Messages
    /// C.2.3.1.1.1.
    HicazsV1: "HICAZS" version 1, CamtStatementParameters
}

/// HKCAZ, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkcaz {
    /// Version 1 (Messages C.2.3.1.1.1).
    V1(HkcazV1),
}

impl Family for Hkcaz {
    const ID: SegmentId = SegmentId::from_static("HKCAZ");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICAZ, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicaz {
    /// Version 1.
    V1(HicazV1),
}

impl Family for Hicaz {
    const ID: SegmentId = SegmentId::from_static("HICAZ");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICAZS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicazs {
    /// Version 1.
    V1(HicazsV1),
}

impl Family for Hicazs {
    const ID: SegmentId = SegmentId::from_static("HICAZS");
    const IMPLEMENTED: &'static [u16] = &[1];
}
