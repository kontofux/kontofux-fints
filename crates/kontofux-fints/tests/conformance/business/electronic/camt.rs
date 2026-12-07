//! [Messages C.2.3.1.2.1] HKECA, HIECA and HIECAS version 1,
//! [Messages D "Parameter Kontoauszug camt" #1].

use kontofux_fints::v3::segment::business::camt::CamtMessages;
use kontofux_fints::v3::segment::business::electronic::ReportPeriod;
use kontofux_fints::v3::segment::business::electronic::camt::{CamtStatementParameters, HiecaV1, HiecasV1, HkecaV1};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{CAMT_053, CAMT_053_WIRE, KTI, bin, wire};
use crate::business::values::{bytes, date, descriptor, kti};
use crate::segments::missing;
use crate::support::segments::{assert_decodes, assert_encodes, assert_round_trip, num};

/// A synthetic camt.053 document: the root element only.
const CAMT_DOCUMENT: &[u8] =
    b"<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.08\"><BkToCstmrStmt/></Document>";

#[test]
fn hkeca_names_the_camt_053_schemas_the_client_reads() {
    // [Messages C.2.3.1.2.1] "Es sind mindestens eine gültige camt.053
    // message laut Vorgabe der BPD einzustellen"; the URN's colons are
    // escaped [Formals H.1.3].
    let request = HkecaV1 {
        account: kti(),
        formats: CamtMessages(vec![descriptor(CAMT_053)]),
        number: None,
        year: None,
        max_entries: None,
        touchdown: None,
    };
    let bytes = format!("HKECA:3:1+{KTI}+{CAMT_053_WIRE}'");
    assert_encodes(&request, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &request);
    let empty = format!("HKECA:3:1+{KTI}'");
    missing::<HkecaV1>(&[(empty.as_bytes(), "formats")]);
}

#[test]
fn hieca_carries_one_camt_053_document_of_the_named_schema() {
    // [Messages C.2.3.1.2.1] camt-Descriptor M, Berichtszeitraum M, the
    // document `bin` M; its number matches the document's LglSeqNb.
    let statement = HiecaV1 {
        descriptor: descriptor(CAMT_053),
        period: ReportPeriod { start: date(2026, 11, 1), end: Some(date(2026, 11, 30)) },
        created: Some(date(2026, 12, 1)),
        year: Some(num(2026)),
        number: Some(num(11)),
        booked: bytes(CAMT_DOCUMENT),
        closing_info: None,
        terms: None,
        advertisement: None,
        iban: None,
        bic: None,
        name: None,
        name2: None,
        name_suffix: None,
        receipt_code: None,
    };
    let encoded = wire(&[
        format!("HIECA:5:1:3+{CAMT_053_WIRE}+20261101:20261130+20261201+2026+11+").as_bytes(),
        &bin(CAMT_DOCUMENT),
        b"'",
    ]);
    assert_decodes(&encoded, &statement);
    assert_encodes(&statement, 5, Some(3), &encoded);
    assert_round_trip::<HiecaV1>(&encoded);
}

#[test]
fn hiecas_lists_the_camt_formats() {
    // [Messages D "Parameter Kontoauszug camt" #1] three `jn` and the
    // formats `an ..256`, 1 to 99.
    let parameters = HiecasV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: CamtStatementParameters {
            number_allowed: true,
            receipt_required: false,
            max_entries_allowed: false,
            formats: vec![descriptor(CAMT_053)],
        },
    };
    let bytes = format!("HIECAS:22:1:4+1+1+0+J:N:N:{CAMT_053_WIRE}'");
    assert_decodes(bytes.as_bytes(), &parameters);
    assert_encodes(&parameters, 22, Some(4), bytes.as_bytes());
    missing::<HiecasV1>(&[(b"HIECAS:22:1:4+1+1+0+J:N:N'", "parameters")]);
}
