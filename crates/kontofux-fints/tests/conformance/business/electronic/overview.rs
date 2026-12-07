//! [Messages C.2.1.1.4.1 to C.2.1.1.4.3] HKKAU, HIKAU and HIKAUS in versions
//! 1 to 3, [Messages D "Quittierung"].

use kontofux_fints::v3::segment::SegmentError;
use kontofux_fints::v3::segment::business::electronic::ReceiptState;
use kontofux_fints::v3::segment::business::electronic::overview::{
    HikauV1, HikauV2, HikauV3, HikausV1, HikausV2, HikausV3, HkkauV1, HkkauV2, HkkauV3,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{KTI, KTV};
use crate::business::values::{date, kti, ktv, time};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_rejects, assert_round_trip, num};

#[test]
fn hkkau_asks_for_the_overview_of_an_account() {
    // [Messages C.2.1.1.4.1] `ktv`; [C.2.1.1.4.2, .3] `kti`, Maximale Anzahl
    // Einträge O.
    let one = HkkauV1 { account: ktv(), max_entries: None, touchdown: None };
    assert_encodes(&one, 3, None, format!("HKKAU:3:1+{KTV}'").as_bytes());
    let two = HkkauV2 { account: kti(), max_entries: Some(num(10)), touchdown: None };
    let bytes = format!("HKKAU:3:2+{KTI}+10'");
    assert_encodes(&two, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &two);
    let three = HkkauV3 { account: kti(), max_entries: None, touchdown: None };
    assert_round_trip::<HkkauV3>(format!("HKKAU:3:3+{KTI}'").as_bytes());
    assert_decodes(format!("HKKAU:3:3+{KTI}'").as_bytes(), &three);
    missing::<HkkauV3>(&[(b"HKKAU:3:3'", "account")]);
}

#[test]
fn hikau2_reports_number_receipt_and_whether_it_can_be_fetched() {
    // [Messages C.2.1.1.4.2] Kontoauszugsnummer M, Quittierung M (0 nicht
    // notwendig, 1 quittiert, 2 Quittung offen), Abholung möglich M, year,
    // date and time of creation, Erstellart O.
    let summary = HikauV2 {
        number: num(11),
        receipt: ReceiptState::Open,
        fetchable: true,
        year: Some(num(2026)),
        created: Some(date(2026, 12, 1)),
        created_at: Some(time(8, 0, 0)),
        creation: Some(an("Internet")),
    };
    let bytes = b"HIKAU:5:2:3+11+2+J+2026+20261201+080000+Internet'";
    assert_decodes(bytes, &summary);
    assert_encodes(&summary, 5, Some(3), bytes);
    malformed::<HikauV2>(&[(b"HIKAU:5:2:3+11+3+J'", "receipt")]);
    missing::<HikauV2>(&[(b"HIKAU:5:2:3+11+2'", "fetchable")]);
}

#[test]
fn hikau3_names_a_statement_by_number_or_document_id() {
    // [Messages C.2.1.1.4.3] Kontoauszugsnummer O, Dokumenten-ID O: "N N
    // nicht zulässig", "J J nicht zulässig".
    let by_id = HikauV3 {
        number: None,
        receipt: ReceiptState::Acknowledged,
        fetchable: true,
        year: Some(num(2026)),
        created: Some(date(2026, 11, 1)),
        created_at: None,
        creation: None,
        document_id: Some(an("DOC-2026-10")),
    };
    let bytes = b"HIKAU:5:3:3++1+J+2026+20261101+++DOC-2026-10'";
    assert_decodes(bytes, &by_id);
    assert_round_trip::<HikauV3>(bytes);
    assert_rejects::<HikauV3>(b"HIKAU:5:3:3++1+J+2026'", SegmentError::missing("number"));
    assert_rejects::<HikauV3>(
        b"HIKAU:5:3:3+10+1+J+2026+20261101+++DOC-2026-10'",
        SegmentError::malformed("document_id"),
    );
}

#[test]
fn hikaus_has_no_parameters_of_its_own() {
    // [Messages C.2.1.1.4.3] HIKAUS: the three elements of Formals D.6 only.
    let parameters = HikausV3 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_decodes(b"HIKAUS:23:3:4+1+1+0'", &parameters);
    assert_encodes(&parameters, 23, Some(4), b"HIKAUS:23:3:4+1+1+0'");
}

#[test]
fn hikau_1_and_2_list_number_receipt_state_and_availability() {
    // [Messages C.2.1.1.4.1, C.2.1.1.4.2 b)] Kontoauszugsnummer, Quittung
    // and Abrufbar M; year, creation date, time and Erstellungsart O; no
    // Dokumenten-ID (version 3 only).
    let listed = |number| (num(number), ReceiptState::Open, true, Some(num(2026)));
    let bytes = b"HIKAU:5:1:3+11+2+J+2026'";
    let v1 = crate::support::segments::decode::<HikauV1>(bytes).unwrap().segment;
    assert_eq!((v1.number, v1.receipt, v1.fetchable, v1.year), listed(11));
    assert_round_trip::<HikauV1>(bytes);
    let bytes = b"HIKAU:5:2:3+12+2+J+2026+20261201'";
    let v2 = crate::support::segments::decode::<HikauV2>(bytes).unwrap().segment;
    assert_eq!((v2.number, v2.receipt, v2.fetchable, v2.year), listed(12));
    assert_eq!(v2.created, Some(date(2026, 12, 1)));
    assert_round_trip::<HikauV2>(bytes);
}

#[test]
fn hikaus_1_and_2_have_no_parameters_of_their_own() {
    // [Messages C.2.1.1.4.1, C.2.1.1.4.2 c)] the three elements of Formals
    // D.6 only.
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    assert_decodes(b"HIKAUS:23:1:4+1+1+0'", &HikausV1 { max_orders, min_signatures, security_class });
    let v2 = HikausV2 { max_orders, min_signatures, security_class };
    assert_encodes(&v2, 23, Some(4), b"HIKAUS:23:2:4+1+1+0'");
}
