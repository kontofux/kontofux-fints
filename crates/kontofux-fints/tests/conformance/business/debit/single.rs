//! [Messages C.10.2.5.4.1, C.10.2.5.4.2] Terminierte SEPA-Einzellastschrift
//! einreichen (HKDSE, HIDSE, HIDSES) and [Messages C.10.2.6.2.1,
//! C.10.2.6.2.2] Terminierte SEPA-Firmeneinzellastschrift einreichen
//! (HKBSE, HIBSE, HIBSES), versions 1 and 2.

use kontofux_fints::v3::segment::business::debit::SequenceLeadTimes;
use kontofux_fints::v3::segment::business::debit::single::{
    DebitLeadTimes, Hibse, HibseV1, HibseV2, Hibses, HibsesV1, HibsesV2, Hidse, HidseV1, HidseV2, Hidses, HidsesV1,
    HidsesV2, Hkbse, HkbseV1, HkbseV2, Hkdse, HkdseV1, HkdseV2,
};
use kontofux_fints::v3::segment::{EncodeError, Family, Role};

use super::{PAIN_008, debit_schema_wire, head, pain_008};
use crate::business::transfer::payments::{account_wire, assert_rows, pain_wire};
use crate::business::values::{descriptor, kti, pain, segment_row};
use crate::segments::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// The canonical order, the same in both versions and both schemes.
macro_rules! order_wire {
    ($id:literal, $version:literal) => {
        concat!($id, ":3:", $version, "+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "'")
    };
}

/// Lead times 2 days (FNAL/RCUR) and 5 days (FRST/OOFF), at most 90.
fn lead_times(min_recurring: u64, min_first: u64, max: u64) -> SequenceLeadTimes {
    SequenceLeadTimes {
        min_recurring: num(min_recurring),
        max_recurring: num(max),
        min_first: num(min_first),
        max_first: num(max),
    }
}

fn hidses_v1(times: SequenceLeadTimes) -> HidsesV1 {
    let (max_orders, min_signatures, security_class) = head();
    HidsesV1 { max_orders, min_signatures, security_class, parameters: times }
}

/// The coded lead times of the example of [Messages D "Minimale
/// Vorlaufzeit SEPA-Lastschrift"] (CORE 2 and 5 days by 12:00), at most 90
/// days for all, purpose codes, and the schema of the transaction.
fn coded() -> DebitLeadTimes {
    DebitLeadTimes {
        min_lead_times: an("0;1;2;120000;0;2;5;120000"),
        max_lead_times: an("0;0;90"),
        purpose_codes: Some(an("CASH;RINP")),
        formats: vec![pain_008()],
    }
}

const HIDSES_V2: &[u8] =
    concat!("HIDSES:21:2:4+1+1+0+0;1;2;120000;0;2;5;120000:0;0;90:CASH;RINP:", debit_schema_wire!(), "'").as_bytes();

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    // [Messages C.10.2.5.4.1, C.10.2.5.4.2, C.10.2.6.2.1, C.10.2.6.2.2]
    // "Kennung", "Version", "Sender".
    assert_rows(&[
        (segment_row::<HkdseV1>(), "HKDSE", 1, Role::Request),
        (segment_row::<HkdseV2>(), "HKDSE", 2, Role::Request),
        (segment_row::<HidseV1>(), "HIDSE", 1, Role::Response),
        (segment_row::<HidseV2>(), "HIDSE", 2, Role::Response),
        (segment_row::<HidsesV1>(), "HIDSES", 1, Role::Parameter),
        (segment_row::<HidsesV2>(), "HIDSES", 2, Role::Parameter),
        (segment_row::<HkbseV1>(), "HKBSE", 1, Role::Request),
        (segment_row::<HkbseV2>(), "HKBSE", 2, Role::Request),
        (segment_row::<HibseV1>(), "HIBSE", 1, Role::Response),
        (segment_row::<HibseV2>(), "HIBSE", 2, Role::Response),
        (segment_row::<HibsesV1>(), "HIBSES", 1, Role::Parameter),
        (segment_row::<HibsesV2>(), "HIBSES", 2, Role::Parameter),
    ]);
}

#[test]
fn the_families_name_the_implemented_versions() {
    // Versions 1 and 2: every version of the 2022 document.
    for (id, versions) in [
        (Hkdse::ID, Hkdse::IMPLEMENTED),
        (Hidse::ID, Hidse::IMPLEMENTED),
        (Hidses::ID, Hidses::IMPLEMENTED),
        (Hkbse::ID, Hkbse::IMPLEMENTED),
        (Hibse::ID, Hibse::IMPLEMENTED),
        (Hibses::ID, Hibses::IMPLEMENTED),
    ] {
        assert_eq!(versions, [1, 2], "{id}");
    }
}

#[test]
fn hkdse_carries_account_schema_and_document_in_both_versions() {
    // [Messages C.10.2.5.4.1, C.10.2.5.4.2] kti, SEPA Descriptor, SEPA pain
    // message, all M: the elements of HKCCS, the date is in the document.
    let v1 = HkdseV1 { account: kti(), descriptor: pain_008(), document: pain() };
    assert_encodes(&v1, 3, None, order_wire!("HKDSE", "1").as_bytes());
    assert_decodes(order_wire!("HKDSE", "1").as_bytes(), &v1);
    let v2 = HkdseV2 { account: kti(), descriptor: pain_008(), document: pain() };
    assert_encodes(&v2, 3, None, order_wire!("HKDSE", "2").as_bytes());
    assert_round_trip::<HkdseV2>(order_wire!("HKDSE", "2").as_bytes());
}

#[test]
fn hkbse_has_the_elements_of_hkdse() {
    // [Messages C.10.2.6.2.1, C.10.2.6.2.2]: the same table; only the local
    // instrument of the document differs (B2B).
    let v1 = HkbseV1 { account: kti(), descriptor: pain_008(), document: pain() };
    assert_encodes(&v1, 3, None, order_wire!("HKBSE", "1").as_bytes());
    let v2 = HkbseV2 { account: kti(), descriptor: descriptor(PAIN_008), document: pain() };
    assert_decodes(order_wire!("HKBSE", "2").as_bytes(), &v2);
    assert_round_trip::<HkbseV1>(order_wire!("HKBSE", "1").as_bytes());
}

#[test]
fn hkdse_table() {
    // [Messages C.10.2.5.4.2] all three elements M; descriptor an ..256.
    missing::<HkdseV2>(&[
        (concat!("HKDSE:3:2++", debit_schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HKDSE:3:2+", account_wire!(), "++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HKDSE:3:2+", account_wire!(), "+", debit_schema_wire!(), "'").as_bytes(), "document"),
    ]);
    malformed::<HkdseV1>(&[(
        concat!("HKDSE:3:1+", account_wire!(), "+", debit_schema_wire!(), "+<Document/>'").as_bytes(),
        "document",
    )]);
    too_long::<HkbseV2>(format!("HKBSE:3:2+{}+{}+{}'", account_wire!(), "u".repeat(257), pain_wire!()).as_bytes());
}

#[test]
fn the_confirmation_returns_the_order_id_if_the_bank_has_one() {
    // [Messages C.10.2.5.4.1] HIDSE Auftragsidentifikation an ..99 O: "Falls
    // das Kreditinstitut schon bei der Einreichung eine
    // Auftragsidentifikation zurückmelden kann, sollte diese Möglichkeit
    // genutzt werden."
    let confirmed = HidseV1 { order_id: Some(an("DEBIT-2026-0001")) };
    assert_encodes(&confirmed, 4, Some(3), b"HIDSE:4:1:3+DEBIT-2026-0001'");
    assert_decodes(b"HIDSE:4:2:3+DEBIT-2026-0001'", &HidseV2 { order_id: Some(an("DEBIT-2026-0001")) });
    assert_decodes(b"HIBSE:4:1:3'", &HibseV1 { order_id: None });
    assert_decodes(b"HIBSE:4:2:3+B2B-1'", &HibseV2 { order_id: Some(an("B2B-1")) });
    too_long::<HidseV2>(format!("HIDSE:4:2:3+{}'", "9".repeat(100)).as_bytes());
}

#[test]
fn hidses_version_1_names_the_lead_times_per_sequence_type() {
    // [Messages D "Parameter terminierte SEPA-Einzellastschrift einreichen"
    // version 1]: Minimale/Maximale Vorlaufzeit FNAL/RCUR, FRST/OOFF, num
    // ..4 M, the minima ">=1".
    let wire = b"HIDSES:21:1:4+1+1+0+2:90:5:90'";
    assert_encodes(&hidses_v1(lead_times(2, 5, 90)), 21, Some(4), wire);
    assert_decodes(wire, &hidses_v1(lead_times(2, 5, 90)));
    assert_round_trip::<HibsesV1>(b"HIBSES:21:1:4+1+1+0+1:30:1:30'");
}

#[test]
fn hidses_version_1_table() {
    // [Messages D] all four M; minima >= 1; the D.6 elements M.
    missing::<HidsesV1>(&[
        (b"HIDSES:21:1:4+1+1+0+2:90:5'", "parameters"),
        (b"HIDSES:21:1:4+1+1+0'", "parameters"),
        (b"HIDSES:21:1:4++1+0+2:90:5:90'", "max_orders"),
    ]);
    malformed::<HidsesV1>(&[
        (b"HIDSES:21:1:4+1+1+0+0:90:5:90'", "parameters"),
        (b"HIDSES:21:1:4+1+1+0+2:90:5:12345'", "parameters"),
        (b"HIDSES:21:1:4+1+4+0+2:90:5:90'", "min_signatures"),
    ]);
}

#[test]
fn a_maximum_below_its_minimum_is_not_written() {
    // [Messages D "Maximale Vorlaufzeit FNAL/RCUR"] "Die maximale
    // Vorlaufzeit muss größer oder gleich der minimalen Vorlaufzeit sein."
    let mut times = lead_times(2, 5, 90);
    times.max_first = num(4);
    assert_encode_fails(&hidses_v1(times), EncodeError::Invalid { field: "parameters" });
    assert_encodes(&hidses_v1(lead_times(5, 5, 5)), 21, Some(4), b"HIDSES:21:1:4+1+1+0+5:5:5:5'");
}

#[test]
fn hidses_version_2_carries_the_coded_lead_times_and_the_schemas() {
    // [Messages D "Parameter terminierter SEPA-Einzellastschrift einreichen"
    // version 2]: Minimale and Maximale Vorlaufzeit SEPA-Lastschrift an ..99
    // M, Zulässige Purpose Codes an ..4096 O, Unterstützte
    // SEPA-Datenformate an ..256 O ..9. The semicolons are text.
    let (max_orders, min_signatures, security_class) = head();
    let parameters = HidsesV2 { max_orders, min_signatures, security_class, parameters: coded() };
    assert_encodes(&parameters, 21, Some(4), HIDSES_V2);
    assert_decodes(HIDSES_V2, &parameters);
    assert_round_trip::<HibsesV2>(b"HIBSES:21:2:4+1+1+0+0;1;120000:0;90'");
}

#[test]
fn hidses_version_2_table() {
    // [Messages D] both lead times M; at most 9 schemas.
    missing::<HidsesV2>(&[(b"HIDSES:21:2:4+1+1+0+0;1;2;120000'", "parameters")]);
    let ten = [debit_schema_wire!(); 10].join(":");
    let too_many = format!("HIDSES:21:2:4+1+1+0+0;0;2;120000:0;0;90::{ten}'");
    malformed::<HidsesV2>(&[(too_many.as_bytes(), "parameters")]);
    too_long::<HidsesV2>(format!("HIDSES:21:2:4+1+1+0+{}:0;0;90'", "0".repeat(100)).as_bytes());
}
