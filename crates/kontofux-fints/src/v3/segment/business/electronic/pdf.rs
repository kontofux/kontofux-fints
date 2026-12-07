//! Elektronischer Kontoauszug PDF: HKEKP, HIEKP and HIEKPS in versions 1
//! and 2 (Messages C.2.5.1, C.2.5.2).
//!
//! The request is the same in both versions. HIEKP 1 carries the PDF and
//! the receipt code only, base64 encoded "entgegen der Festlegung im Data
//! Dictionary in diesem speziellen Fall"; HIEKP 2 adds the period, the
//! statement's number, the account, its names and a file name, and is
//! base64 encoded exactly where HIEKPS 2 says "base64 kodiert" `J`.

use super::{ReportPeriod, StatementNumber, StatementYear};
use crate::types::{Bic, Date, Iban, SegmentId, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{An, Bytes, Num};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter Kontoauszug PDF, DEG version 1 (Messages D): HIEKPS 1.
    #[derive(Clone, PartialEq, Eq)]
    pub struct PdfParametersV1 {
        /// Kontoauszugsnummer erlaubt (`jn`, M).
        number_allowed: bool [M],
        /// Quittierung benötigt (`jn`, M).
        receipt_required: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
    }
}

crate::group! {
    /// Parameter Kontoauszug PDF, DEG version 2 (Messages D): HIEKPS 2.
    #[derive(Clone, PartialEq, Eq)]
    pub struct PdfParametersV2 {
        /// Kontoauszugsnummer erlaubt (`jn`, M).
        number_allowed: bool [M],
        /// Quittierung benötigt (`jn`, M).
        receipt_required: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// base64 kodiert (`jn`, M): whether HIEKP 2 carries the PDF base64
        /// encoded.
        base64: bool [M],
    }
}

/// Declares HKEKP of one version: both versions have the same table.
macro_rules! hkekp {
    ($name:ident, $version:literal, $doc:literal) => {
        crate::segment! {
            #[doc = $doc]
            pub struct $name: "HKEKP" version $version, Request {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// Kontoauszugsnummer (`num ..5`, C, > 0): O if
                /// "Kontoauszugsnummer erlaubt" (BPD) = `J`, N otherwise.
                number: Option<StatementNumber> [C nonzero],
                /// Kontoauszugsjahr (`num 4`, C, > 0): as the number.
                year: Option<StatementYear> [C nonzero],
                /// Maximale Anzahl Einträge (`num ..4`, C, > 0).
                max_entries: Option<Num<4>> [C nonzero],
                /// Aufsetzpunkt (`an ..35`, C).
                touchdown: Option<Touchdown> [C],
            }
        }
    };
}

hkekp!(HkekpV1, 1, "Kontoauszug PDF anfordern, version 1: Messages C.2.5.1.");
hkekp!(HkekpV2, 2, "Kontoauszug PDF anfordern, version 2: Messages C.2.5.2.");

crate::segment! {
    /// Kontoauszug PDF, version 1: Messages C.2.5.1.
    pub struct HiekpV1: "HIEKP" version 1, Response {
        /// Gebuchte Umsätze (`bin ..`, M): the PDF, base64 encoded.
        booked: Bytes [M personal],
        /// Quittungscode (`bin ..`, O).
        receipt_code: Option<Bytes> [O],
    }
}

crate::segment! {
    /// Kontoauszug PDF, version 2: Messages C.2.5.2.
    pub struct HiekpV2: "HIEKP" version 2, Response {
        /// Gebuchte Umsätze (`bin ..`, M): the PDF, base64 encoded if the
        /// BPD say so.
        booked: Bytes [M personal],
        /// Berichtszeitraum (DEG version 2, M).
        period: ReportPeriod [M],
        /// Erstellungsdatum Kontoauszug (`dat`, O).
        created: Option<Date> [O],
        /// Kontoauszugsjahr (`num 4`, O).
        year: Option<StatementYear> [O],
        /// Kontoauszugsnummer (`num ..5`, O).
        number: Option<StatementNumber> [O],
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
        /// Dateiname (`an ..256`, O).
        file_name: Option<An<256>> [O personal],
        /// Quittungscode (`bin ..`, O).
        receipt_code: Option<Bytes> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Kontoauszug PDF Parameter, version 1: Messages C.2.5.1.
    HiekpsV1: "HIEKPS" version 1, PdfParametersV1
}

crate::v3::segment::parameters::parameter_segment! {
    /// Kontoauszug PDF Parameter, version 2: Messages C.2.5.2.
    HiekpsV2: "HIEKPS" version 2, PdfParametersV2
}

/// HKEKP, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkekp {
    /// Version 1.
    V1(HkekpV1),
    /// Version 2.
    V2(HkekpV2),
}

impl Family for Hkekp {
    const ID: SegmentId = SegmentId::from_static("HKEKP");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}
