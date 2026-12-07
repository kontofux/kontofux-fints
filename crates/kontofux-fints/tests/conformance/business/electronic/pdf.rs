//! [Messages C.2.5.1, C.2.5.2] HKEKP, HIEKP and HIEKPS in versions 1 and 2,
//! [Messages D "Parameter Kontoauszug PDF" #1, #2].

use kontofux_fints::v3::segment::business::electronic::ReportPeriod;
use kontofux_fints::v3::segment::business::electronic::pdf::{
    HiekpV1, HiekpV2, HiekpsV1, HiekpsV2, HkekpV1, HkekpV2, PdfParametersV1, PdfParametersV2,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{KTI, PDF, RECEIPT_CODE, bin, wire};
use crate::business::values::{BIC, IBAN, bic, bytes, date, iban, kti};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

/// [`PDF`] base64 encoded, as HIEKP 1 carries it.
const PDF_BASE64: &[u8] = b"JVBERi0xLjcKJSArOic/QAolJUVPRgo=";

#[test]
fn hkekp_asks_for_new_statements_or_one_by_number() {
    // [Messages C.2.5.1, C.2.5.2] the same table in both versions: kti M,
    // number and year C (BPD "Kontoauszugsnummer erlaubt"), Maximale
    // Anzahl Einträge C, Aufsetzpunkt C. Empty number: "alle bislang nicht
    // abgerufenen Kontoauszüge".
    let new = HkekpV2 { account: kti(), number: None, year: None, max_entries: None, touchdown: None };
    let bytes = format!("HKEKP:3:2+{KTI}'");
    assert_encodes(&new, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &new);

    let again =
        HkekpV1 { account: kti(), number: Some(num(11)), year: Some(num(2026)), max_entries: None, touchdown: None };
    let bytes = format!("HKEKP:3:1+{KTI}+11+2026'");
    assert_encodes(&again, 3, None, bytes.as_bytes());
    assert_round_trip::<HkekpV1>(bytes.as_bytes());
}

#[test]
fn hkekp_table() {
    missing::<HkekpV2>(&[(b"HKEKP:3:2'", "account")]);
    let zero = format!("HKEKP:3:2+{KTI}+0'");
    malformed::<HkekpV2>(&[(zero.as_bytes(), "number")]);
}

#[test]
fn hiekp1_carries_the_pdf_base64_encoded() {
    // [Messages C.2.5.1] "Kreditinstitutsseitig werden die Daten entgegen der
    // Festlegung im Data Dictionary in diesem speziellen Fall (!)
    // base64-kodiert eingestellt": the segment keeps the bytes as received.
    let statement = HiekpV1 { booked: bytes(PDF_BASE64), receipt_code: Some(bytes(RECEIPT_CODE)) };
    let encoded = wire(&[b"HIEKP:5:1:3+", &bin(PDF_BASE64), b"+", &bin(RECEIPT_CODE), b"'"]);
    assert_decodes(&encoded, &statement);
    assert_encodes(&statement, 5, Some(3), &encoded);
}

#[test]
fn hiekp2_describes_the_document() {
    // [Messages C.2.5.2] the PDF first, then Berichtszeitraum, creation,
    // year, number, account, names, Dateiname and Quittungscode.
    let statement = HiekpV2 {
        booked: bytes(PDF),
        period: ReportPeriod { start: date(2026, 11, 1), end: Some(date(2026, 11, 30)) },
        created: Some(date(2026, 12, 1)),
        year: Some(num(2026)),
        number: Some(num(11)),
        iban: Some(iban(IBAN)),
        bic: Some(bic(BIC)),
        name: Some(an("Erika Mustermann")),
        name2: None,
        name_suffix: None,
        file_name: Some(an("Kontoauszug_2026_11.pdf")),
        receipt_code: Some(bytes(RECEIPT_CODE)),
    };
    let encoded = wire(&[
        b"HIEKP:5:2:3+",
        &bin(PDF),
        format!("+20261101:20261130+20261201+2026+11+{IBAN}+{BIC}+Erika Mustermann+++Kontoauszug_2026_11.pdf+")
            .as_bytes(),
        &bin(RECEIPT_CODE),
        b"'",
    ]);
    assert_decodes(&encoded, &statement);
    assert_encodes(&statement, 5, Some(3), &encoded);
    assert_round_trip::<HiekpV2>(&encoded);
}

#[test]
fn hiekp2_needs_the_document_and_the_period() {
    // [Messages C.2.5.2] Gebuchte Umsätze M, Berichtszeitraum M.
    let no_period = wire(&[b"HIEKP:5:2:3+", &bin(PDF), b"'"]);
    missing::<HiekpV2>(&[(b"HIEKP:5:2:3'", "booked"), (&no_period, "period")]);
}

#[test]
fn hiekps_says_whether_the_pdf_is_base64_encoded() {
    // [Messages D "Parameter Kontoauszug PDF" #1] three `jn`; #2 adds
    // "base64 kodiert".
    let one = HiekpsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: PdfParametersV1 { number_allowed: true, receipt_required: true, max_entries_allowed: false },
    };
    assert_decodes(b"HIEKPS:20:1:4+1+1+0+J:J:N'", &one);
    let two = HiekpsV2 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: PdfParametersV2 {
            number_allowed: true,
            receipt_required: true,
            max_entries_allowed: false,
            base64: true,
        },
    };
    assert_decodes(b"HIEKPS:20:2:4+1+1+0+J:J:N:J'", &two);
    assert_encodes(&two, 20, Some(4), b"HIEKPS:20:2:4+1+1+0+J:J:N:J'");
    missing::<HiekpsV2>(&[(b"HIEKPS:20:2:4+1+1+0+J:J:N'", "parameters")]);
}
