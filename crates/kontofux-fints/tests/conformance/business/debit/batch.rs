//! [Messages C.10.3.2.2.1, C.10.3.2.2.2] Terminierte SEPA-Sammellastschrift
//! einreichen (HKDME, HIDME, HIDMES) and [Messages C.10.3.3.2.1,
//! C.10.3.3.2.2] Terminierte SEPA-Firmensammellastschrift einreichen
//! (HKBME, HIBME, HIBMES), versions 1 and 2.

use kontofux_fints::v3::segment::business::debit::SequenceLeadTimes;
use kontofux_fints::v3::segment::business::debit::batch::{
    BatchDebitParametersV1, BatchDebitParametersV2, Hibme, HibmeV1, HibmeV2, Hibmes, HibmesV1, HibmesV2, Hidme,
    HidmeV1, HidmeV2, Hidmes, HidmesV1, HidmesV2, Hkbme, HkbmeV1, HkbmeV2, Hkdme, HkdmeV1, HkdmeV2,
};
use kontofux_fints::v3::segment::{Family, Role};

use super::{debit_schema_wire, head, pain_008};
use crate::business::transfer::payments::{account_wire, assert_rows, pain_wire};
use crate::business::values::{eur, kti, pain, segment_row};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

/// The canonical batch: a sum of 72 EUR, no "Einzelbuchung gewünscht" (its
/// position kept [Formals H.1.5]), the pain.008 schema and document.
const HKDME: &[u8] =
    concat!("HKDME:3:2+", account_wire!(), "+72,:EUR++", debit_schema_wire!(), "+", pain_wire!(), "'").as_bytes();

fn hkdme() -> HkdmeV2 {
    HkdmeV2 {
        account: kti(),
        control_sum: Some(eur(72, 0)),
        single_booking: None,
        descriptor: pain_008(),
        document: pain(),
    }
}

fn v1_parameters(control_sum_required: bool) -> HidmesV1 {
    let (max_orders, min_signatures, security_class) = head();
    let parameters = BatchDebitParametersV1 {
        lead_times: SequenceLeadTimes {
            min_recurring: num(2),
            max_recurring: num(90),
            min_first: num(5),
            max_first: num(90),
        },
        max_transactions: num(1000),
        control_sum_required,
        single_booking_allowed: false,
    };
    HidmesV1 { max_orders, min_signatures, security_class, parameters }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    assert_rows(&[
        (segment_row::<HkdmeV1>(), "HKDME", 1, Role::Request),
        (segment_row::<HkdmeV2>(), "HKDME", 2, Role::Request),
        (segment_row::<HidmeV1>(), "HIDME", 1, Role::Response),
        (segment_row::<HidmeV2>(), "HIDME", 2, Role::Response),
        (segment_row::<HidmesV1>(), "HIDMES", 1, Role::Parameter),
        (segment_row::<HidmesV2>(), "HIDMES", 2, Role::Parameter),
        (segment_row::<HkbmeV1>(), "HKBME", 1, Role::Request),
        (segment_row::<HkbmeV2>(), "HKBME", 2, Role::Request),
        (segment_row::<HibmeV1>(), "HIBME", 1, Role::Response),
        (segment_row::<HibmeV2>(), "HIBME", 2, Role::Response),
        (segment_row::<HibmesV1>(), "HIBMES", 1, Role::Parameter),
        (segment_row::<HibmesV2>(), "HIBMES", 2, Role::Parameter),
    ]);
    for versions in [
        Hkdme::IMPLEMENTED,
        Hidme::IMPLEMENTED,
        Hidmes::IMPLEMENTED,
        Hkbme::IMPLEMENTED,
        Hibme::IMPLEMENTED,
        Hibmes::IMPLEMENTED,
    ] {
        assert_eq!(versions, [1, 2]);
    }
}

#[test]
fn hkdme_states_the_sum_and_leaves_single_booking_out() {
    // [Messages C.10.3.2.2.2] kti M, Summenfeld btg C, Einzelbuchung
    // gewünscht jn C, SEPA Descriptor M, SEPA pain message M.
    assert_encodes(&hkdme(), 3, None, HKDME);
    assert_decodes(HKDME, &hkdme());
    assert_round_trip::<HkdmeV2>(HKDME);
}

#[test]
fn hkdme_without_sum_but_with_single_booking() {
    // [Messages C.10.3.2.2.1] Summenfeld "O: sonst"; "Einzelbuchung
    // gewünscht" "O: „Einzelbuchung erlaubt“ (BPD) = „J“".
    let order = HkdmeV1 {
        account: kti(),
        control_sum: None,
        single_booking: Some(true),
        descriptor: pain_008(),
        document: pain(),
    };
    let wire = concat!("HKDME:3:1+", account_wire!(), "++J+", debit_schema_wire!(), "+", pain_wire!(), "'");
    assert_encodes(&order, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &order);
}

#[test]
fn hkbme_has_the_elements_of_hkdme() {
    // [Messages C.10.3.3.2.1, C.10.3.3.2.2]: the same table, local
    // instrument B2B in the document.
    let wire = concat!("HKBME:3:2+", account_wire!(), "+72,:EUR++", debit_schema_wire!(), "+", pain_wire!(), "'");
    let order = HkbmeV2 {
        account: kti(),
        control_sum: Some(eur(72, 0)),
        single_booking: None,
        descriptor: pain_008(),
        document: pain(),
    };
    assert_decodes(wire.as_bytes(), &order);
    assert_round_trip::<HkbmeV1>(wire.replace("HKBME:3:2", "HKBME:3:1").as_bytes());
}

#[test]
fn hkdme_table() {
    missing::<HkdmeV2>(&[
        (concat!("HKDME:3:2++72,:EUR++", debit_schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HKDME:3:2+", account_wire!(), "+72,:EUR+++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HKDME:3:2+", account_wire!(), "+72,:EUR++", debit_schema_wire!(), "'").as_bytes(), "document"),
    ]);
    malformed::<HkdmeV2>(&[
        (
            concat!("HKDME:3:2+", account_wire!(), "+72,:EUR+X+", debit_schema_wire!(), "+", pain_wire!(), "'")
                .as_bytes(),
            "single_booking",
        ),
        (
            concat!("HKDME:3:2+", account_wire!(), "+72:EUR++", debit_schema_wire!(), "+", pain_wire!(), "'")
                .as_bytes(),
            "control_sum",
        ),
    ]);
}

#[test]
fn the_confirmation_returns_the_order_id() {
    // [Messages C.10.3.2.2.1] HIDME: Auftragsidentifikation an ..99 O.
    assert_decodes(b"HIDME:4:1:3+BATCH-0001'", &HidmeV1 { order_id: Some(an("BATCH-0001")) });
    assert_decodes(b"HIDME:4:2:3'", &HidmeV2 { order_id: None });
    assert_decodes(b"HIBME:4:1:3+B2B-BATCH-1'", &HibmeV1 { order_id: Some(an("B2B-BATCH-1")) });
    assert_round_trip::<HibmeV2>(b"HIBME:4:2:3+B2B-BATCH-1'");
}

#[test]
fn hidmes_version_1_names_lead_times_limit_sum_and_single_booking() {
    // [Messages D "Parameter terminierte SEPA-Sammellastschrift einreichen"
    // version 1]: the four lead times, Maximale Anzahl
    // DirectDebitTransferTransactionInformation num ..7, Summenfeld
    // benötigt jn, Einzelbuchung erlaubt jn, all M.
    let wire = b"HIDMES:22:1:4+1+1+0+2:90:5:90:1000:J:N'";
    assert_encodes(&v1_parameters(true), 22, Some(4), wire);
    assert_decodes(wire, &v1_parameters(true));
    assert_round_trip::<HibmesV1>(b"HIBMES:22:1:4+1+1+0+1:30:1:30:0:N:J'");
    missing::<HidmesV1>(&[(b"HIDMES:22:1:4+1+1+0+2:90:5:90:1000:J'", "parameters")]);
    malformed::<HidmesV1>(&[(b"HIDMES:22:1:4+1+1+0+2:90:5:90:12345678:J:N'", "parameters")]);
}

#[test]
fn hidmes_version_2_carries_coded_lead_times_purposes_and_schemas() {
    // [Messages D, version 2]: Minimale/Maximale Vorlaufzeit
    // SEPA-Lastschrift an ..99, Maximale Anzahl …, Summenfeld benötigt,
    // Einzelbuchung erlaubt, Zulässige Purpose Codes O, Unterstützte
    // SEPA-Datenformate O ..9.
    let (max_orders, min_signatures, security_class) = head();
    let parameters = HidmesV2 {
        max_orders,
        min_signatures,
        security_class,
        parameters: BatchDebitParametersV2 {
            min_lead_times: an("0;0;2;120000"),
            max_lead_times: an("0;0;90"),
            max_transactions: num(1000),
            control_sum_required: true,
            single_booking_allowed: false,
            purpose_codes: None,
            formats: vec![pain_008()],
        },
    };
    let wire = concat!("HIDMES:22:2:4+1+1+0+0;0;2;120000:0;0;90:1000:J:N::", debit_schema_wire!(), "'");
    assert_encodes(&parameters, 22, Some(4), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &parameters);
    assert_round_trip::<HibmesV2>(b"HIBMES:22:2:4+1+1+0+0;1;120000:0;90:0:N:N'");
}
