//! Elektronischer Kontoauszug (camt): HKECA, HIECA and HIECAS in version 1
//! (Messages C.2.3.1.2.1).
//!
//! HIECA carries one camt.053 document of the schema its camt-Descriptor
//! names; its statement number matches the document's `LglSeqNb`.

use super::statement::StatementText;
use super::{ReportPeriod, StatementNumber, StatementYear};
use crate::types::{Bic, Date, Iban, SegmentId, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::business::camt::{CamtDescriptor, CamtMessages};
use crate::v3::segment::element::{An, Bytes, Num};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter Kontoauszug camt, DEG version 1 (Messages D): HIECAS 1.
    #[derive(Clone, PartialEq, Eq)]
    pub struct CamtStatementParameters {
        /// Kontoauszugsnummer erlaubt (`jn`, M).
        number_allowed: bool [M],
        /// Quittierung benötigt (`jn`, M).
        receipt_required: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Unterstützte camt-Datenformate (`an ..256`, M, up to 99).
        formats: Vec<CamtDescriptor> [M *99],
    }
}

crate::segment! {
    /// Kontoauszug camt anfordern, version 1: Messages C.2.3.1.2.1.
    pub struct HkecaV1: "HKECA" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Unterstützte camt-messages (DEG, M): at least one camt.053
        /// schema of the BPD.
        formats: CamtMessages [M],
        /// Kontoauszugsnummer (`num ..5`, C, > 0).
        number: Option<StatementNumber> [C nonzero],
        /// Kontoauszugsjahr (`num 4`, C, > 0).
        year: Option<StatementYear> [C nonzero],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Kontoauszug camt, version 1: Messages C.2.3.1.2.1.
    pub struct HiecaV1: "HIECA" version 1, Response {
        /// camt-Descriptor (`an ..256`, M): the schema of the document.
        descriptor: CamtDescriptor [M],
        /// Berichtszeitraum (DEG version 2, M).
        period: ReportPeriod [M],
        /// Erstellungsdatum Kontoauszug (`dat`, O).
        created: Option<Date> [O],
        /// Kontoauszugsjahr (`num 4`, O).
        year: Option<StatementYear> [O],
        /// Kontoauszugsnummer (`num ..5`, O).
        number: Option<StatementNumber> [O],
        /// Gebuchte Umsätze (`bin ..`, M): one camt.053 document.
        booked: Bytes [M personal],
        /// Informationen zum Rechnungsabschluss (`txt ..65536`, O).
        closing_info: Option<StatementText> [O personal],
        /// Informationen zu Kundenbedingungen (`txt ..65536`, O).
        terms: Option<StatementText> [O],
        /// Werbetext (`txt ..65536`, O).
        advertisement: Option<StatementText> [O],
        /// IBAN Konto (`an ..34`, O).
        iban: Option<Iban> [O personal],
        /// BIC Konto (`an ..11`, O).
        bic: Option<Bic> [O],
        /// Auszugsname 1 (`an ..35`, O).
        name: Option<An<35>> [O personal],
        /// Auszugsname 2 (`an ..35`, O).
        name2: Option<An<35>> [O personal],
        /// Namenszusatz (`an ..35`, O).
        name_suffix: Option<An<35>> [O personal],
        /// Quittungscode (`bin ..`, O).
        receipt_code: Option<Bytes> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Kontoauszug camt Parameter, version 1: Messages C.2.3.1.2.1.
    HiecasV1: "HIECAS" version 1, CamtStatementParameters
}

/// HKECA, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkeca {
    /// Version 1.
    V1(HkecaV1),
}

impl Family for Hkeca {
    const ID: SegmentId = SegmentId::from_static("HKECA");
    const IMPLEMENTED: &'static [u16] = &[1];
}
