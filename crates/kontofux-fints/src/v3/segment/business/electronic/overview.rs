//! Übersicht Kontoauszüge: HKKAU, HIKAU and HIKAUS in versions 1 to 3
//! (Messages C.2.1.1.4.1 to C.2.1.1.4.3).
//!
//! One HIKAU per statement: its number, whether it was acknowledged and
//! whether it can be fetched (again). Version 1 names the account as
//! `ktv`; version 3 adds the Dokumenten-ID, which replaces the then
//! optional number: exactly one of the two is given.

use super::{DocumentId, ReceiptState, StatementNumber, StatementYear};
use crate::types::{Date, SegmentId, Time, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Kti, Ktv};

crate::segment! {
    /// Übersicht Kontoauszüge, version 1: Messages C.2.1.1.4.1.
    pub struct HkkauV1: "HKKAU" version 1, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe
        /// Anzahl Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Übersicht Kontoauszüge, version 2 (SEPA): Messages C.2.1.1.4.2.
    pub struct HkkauV2: "HKKAU" version 2, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Maximale Anzahl Einträge (`num ..4`, O, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Übersicht Kontoauszüge, version 3: Messages C.2.1.1.4.3.
    pub struct HkkauV3: "HKKAU" version 3, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Maximale Anzahl Einträge (`num ..4`, O, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
    }
}

/// Declares HIKAU of versions 1 and 2, which share their table.
macro_rules! hikau {
    ($name:ident, $version:literal, $doc:literal) => {
        crate::segment! {
            #[doc = $doc]
            pub struct $name: "HIKAU" version $version, Response {
                /// Kontoauszugsnummer (`num ..5`, M).
                number: StatementNumber [M],
                /// Quittierung (`code 1`, M).
                receipt: ReceiptState [M],
                /// Abholung möglich J/N (`jn`, M).
                fetchable: bool [M],
                /// Jahr (`num 4`, O).
                year: Option<StatementYear> [O],
                /// Datum der Erstellung (`dat`, O).
                created: Option<Date> [O],
                /// Uhrzeit der Erstellung (`tim`, O).
                created_at: Option<Time> [O],
                /// Erstellart (`an ..30`, O): for example "Kontoauszugsdrucker".
                creation: Option<An<30>> [O],
            }
        }
    };
}

hikau!(HikauV1, 1, "Übersicht Kontoauszüge, version 1: Messages C.2.1.1.4.1.");
hikau!(HikauV2, 2, "Übersicht Kontoauszüge, version 2: Messages C.2.1.1.4.2.");

crate::segment! {
    /// Übersicht Kontoauszüge, version 3: Messages C.2.1.1.4.3. Exactly one
    /// of number and Dokumenten-ID.
    pub struct HikauV3: "HIKAU" version 3, Response, check = hikau3_rules {
        /// Kontoauszugsnummer (`num ..5`, O).
        number: Option<StatementNumber> [O],
        /// Quittierung (`code 1`, M).
        receipt: ReceiptState [M],
        /// Abholung möglich J/N (`jn`, M).
        fetchable: bool [M],
        /// Jahr (`num 4`, O).
        year: Option<StatementYear> [O],
        /// Datum der Erstellung (`dat`, O).
        created: Option<Date> [O],
        /// Uhrzeit der Erstellung (`tim`, O).
        created_at: Option<Time> [O],
        /// Erstellart (`an ..30`, O).
        creation: Option<An<30>> [O],
        /// Dokumenten-ID (`an ..256`, O).
        document_id: Option<DocumentId> [O],
    }
}

/// [Messages C.2.1.1.4.3] Kontoauszugsnummer and Dokumenten-ID: "N N
/// nicht zulässig", "J J nicht zulässig".
fn hikau3_rules(hikau: &HikauV3, _: Direction) -> Result<(), Violation> {
    super::number_or_document_id(hikau.number.as_ref(), hikau.document_id.as_ref(), true)
}

/// Declares HIKAUS of one version: only the three elements of Formals D.6.
macro_rules! hikaus {
    ($name:ident, $version:literal, $doc:literal) => {
        crate::v3::segment::parameters::parameter_segment! {
            #[doc = $doc]
            $name: "HIKAUS" version $version
        }
    };
}

hikaus!(HikausV1, 1, "Übersicht Kontoauszüge Parameter, version 1: Messages C.2.1.1.4.1.");
hikaus!(HikausV2, 2, "Übersicht Kontoauszüge Parameter, version 2: Messages C.2.1.1.4.2.");
hikaus!(HikausV3, 3, "Übersicht Kontoauszüge Parameter, version 3: Messages C.2.1.1.4.3.");

/// HKKAU, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkkau {
    /// Version 1 (`ktv`).
    V1(HkkauV1),
    /// Version 2 (`kti`).
    V2(HkkauV2),
    /// Version 3 (Dokumenten-ID in the answer).
    V3(HkkauV3),
}

impl Family for Hkkau {
    const ID: SegmentId = SegmentId::from_static("HKKAU");
    const IMPLEMENTED: &'static [u16] = &[1, 2, 3];
}
