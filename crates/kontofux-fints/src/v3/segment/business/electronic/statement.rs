//! Kontoauszug: HKEKA, HIEKA and HIEKAS in versions 3 to 6 (Messages
//! C.2.1.1.3.3 to C.2.1.1.3.6).
//!
//! Version 3 names the account as `ktv`, the others as `kti`. Version 5
//! adds the creation date, year and number of the statement to HIEKA (the
//! number matches field 28C of the MT 940 it carries); version 6 adds the
//! Dokumenten-ID, an alternative to the statement number: never both.

use super::{DocumentId, ReportPeriod, StatementFormatCode, StatementNumber, StatementParameters, StatementYear};
use crate::types::{Bic, Date, Iban, SegmentId, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{An, Bytes, Num, Txt};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Kti, Ktv};

/// The free texts of a statement (`txt ..65536`, Messages D).
pub type StatementText = Txt<65536>;

crate::segment! {
    /// Kontoauszug anfordern, version 3: Messages C.2.1.1.3.3.
    pub struct HkekaV3: "HKEKA" version 3, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Kontoauszugsformat (`code 1`, O): one of the BPD formats.
        format: Option<StatementFormatCode> [O],
        /// Kontoauszugsnummer (`num ..5`, C, > 0): O if "Kontoauszugsnummer
        /// erlaubt" (BPD) = `J`, N otherwise.
        number: Option<StatementNumber> [C nonzero],
        /// Kontoauszugsjahr (`num 4`, C, > 0): as the number.
        year: Option<StatementYear> [C nonzero],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Kontoauszug anfordern, version 4 (SEPA): Messages C.2.1.1.3.4.
    pub struct HkekaV4: "HKEKA" version 4, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Kontoauszugsformat (`code 1`, O).
        format: Option<StatementFormatCode> [O],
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
    /// Kontoauszug anfordern, version 5: Messages C.2.1.1.3.5. Without a
    /// number every statement not fetched yet is delivered.
    pub struct HkekaV5: "HKEKA" version 5, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Kontoauszugsformat (`code 1`, O).
        format: Option<StatementFormatCode> [O],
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
    /// Kontoauszug anfordern, version 6: Messages C.2.1.1.3.6. Number and
    /// Dokumenten-ID are not both given.
    pub struct HkekaV6: "HKEKA" version 6, Request, check = hkeka6_rules {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Kontoauszugsformat (`code 1`, O).
        format: Option<StatementFormatCode> [O],
        /// Kontoauszugsnummer (`num ..5`, C, > 0).
        number: Option<StatementNumber> [C nonzero],
        /// Kontoauszugsjahr (`num 4`, C, > 0).
        year: Option<StatementYear> [C nonzero],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
        /// Dokumenten-ID (`an ..256`, O): instead of the number.
        document_id: Option<DocumentId> [O],
    }
}

crate::segment! {
    /// Kontoauszug, version 3: Messages C.2.1.1.3.3.
    pub struct HiekaV3: "HIEKA" version 3, Response {
        /// Kontoauszugsformat (`code 1`, M).
        format: StatementFormatCode [M],
        /// Berichtszeitraum (DEG version 2, M).
        period: ReportPeriod [M],
        /// Gebuchte Umsätze (`bin ..`, M): in the format named.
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
        /// Quittungscode (`bin ..`, O): returned with the acknowledgement.
        receipt_code: Option<Bytes> [O],
    }
}

crate::segment! {
    /// Kontoauszug, version 4: Messages C.2.1.1.3.4 (the table of version 3).
    pub struct HiekaV4: "HIEKA" version 4, Response {
        /// Kontoauszugsformat (`code 1`, M).
        format: StatementFormatCode [M],
        /// Berichtszeitraum (DEG version 2, M).
        period: ReportPeriod [M],
        /// Gebuchte Umsätze (`bin ..`, M).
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

crate::segment! {
    /// Kontoauszug, version 5: Messages C.2.1.1.3.5.
    pub struct HiekaV5: "HIEKA" version 5, Response {
        /// Kontoauszugsformat (`code 1`, M).
        format: StatementFormatCode [M],
        /// Berichtszeitraum (DEG version 2, M).
        period: ReportPeriod [M],
        /// Erstellungsdatum Kontoauszug (`dat`, O).
        created: Option<Date> [O],
        /// Kontoauszugsjahr (`num 4`, O).
        year: Option<StatementYear> [O],
        /// Kontoauszugsnummer (`num ..5`, O): field 28C of the MT 940.
        number: Option<StatementNumber> [O],
        /// Gebuchte Umsätze (`bin ..`, M).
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

crate::segment! {
    /// Kontoauszug, version 6: Messages C.2.1.1.3.6.
    pub struct HiekaV6: "HIEKA" version 6, Response {
        /// Kontoauszugsformat (`code 1`, M).
        format: StatementFormatCode [M],
        /// Berichtszeitraum (DEG version 2, M).
        period: ReportPeriod [M],
        /// Erstellungsdatum Kontoauszug (`dat`, O).
        created: Option<Date> [O],
        /// Kontoauszugsjahr (`num 4`, O).
        year: Option<StatementYear> [O],
        /// Kontoauszugsnummer (`num ..5`, O).
        number: Option<StatementNumber> [O],
        /// Gebuchte Umsätze (`bin ..`, M).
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
        /// Dokumenten-ID (`an ..256`, O).
        document_id: Option<DocumentId> [O],
    }
}

/// Declares the parameter segment HIEKAS of one version: the three
/// elements of Formals D.6 and Parameter Kontoauszug version 2.
macro_rules! hiekas {
    ($name:ident, $version:literal, $doc:literal) => {
        crate::v3::segment::parameters::parameter_segment! {
            #[doc = $doc]
            $name: "HIEKAS" version $version, StatementParameters
        }
    };
}

hiekas!(HiekasV3, 3, "Kontoauszug Parameter, version 3: Messages C.2.1.1.3.3.");
hiekas!(HiekasV4, 4, "Kontoauszug Parameter, version 4: Messages C.2.1.1.3.4.");
hiekas!(HiekasV5, 5, "Kontoauszug Parameter, version 5: Messages C.2.1.1.3.5.");
hiekas!(HiekasV6, 6, "Kontoauszug Parameter, version 6: Messages C.2.1.1.3.6.");

/// HKEKA, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkeka {
    /// Version 3 (`ktv`).
    V3(HkekaV3),
    /// Version 4 (`kti`).
    V4(HkekaV4),
    /// Version 5.
    V5(HkekaV5),
    /// Version 6 (Dokumenten-ID).
    V6(HkekaV6),
}

impl Family for Hkeka {
    const ID: SegmentId = SegmentId::from_static("HKEKA");
    const IMPLEMENTED: &'static [u16] = &[3, 4, 5, 6];
}

/// [Messages C.2.1.1.3.6] Belegungsrichtlinien "Dokumenten-ID":
/// Kontoauszugsnummer and Dokumenten-ID together are "nicht zulässig".
fn hkeka6_rules(hkeka: &HkekaV6, _: Direction) -> Result<(), Violation> {
    super::number_or_document_id(hkeka.number.as_ref(), hkeka.document_id.as_ref(), false)
}
