//! [Messages C.10.2.9.1.1] HKIPZ, HIIPZ and HIIPZS version 1,
//! [C.10.2.9.1.2] version 2.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::instant::{
    CancellationCode, HiipzV1, HiipzV2, HiipzsV1, HiipzsV2, HkipzV1, HkipzV2, InstantPaymentParametersV1,
    InstantPaymentParametersV2, SepaOrderStatus,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use crate::business::transfer::payments::{CASES, account_wire, flag, pain_wire, schema, schema_wire, schemas};
use crate::business::values::{PAIN_001, assert_value_round_trip, descriptor, generated, kti, pain};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

const ORDER_V1: &[u8] = concat!("HKIPZ:3:1+", account_wire!(), "+", schema_wire!(), "+", pain_wire!(), "'").as_bytes();
const ORDER_V2: &[u8] =
    concat!("HKIPZ:3:2+", account_wire!(), "+", schema_wire!(), "+", pain_wire!(), "+J'").as_bytes();
const PARAMETERS_V2: &[u8] = concat!("HIIPZS:23:2:4+1+1+0+J:CASH;SALA:", schema_wire!(), "'").as_bytes();

fn order_v2(allow_conversion: Option<bool>) -> HkipzV2 {
    HkipzV2 { account: kti(), descriptor: descriptor(PAIN_001), document: pain(), allow_conversion }
}

fn answer_v2(cancellation: Option<CancellationCode>, status: Option<SepaOrderStatus>) -> HiipzV2 {
    HiipzV2 { order_id: an("INSTANT-0001"), cancellation, status }
}

fn parameters_v2() -> HiipzsV2 {
    HiipzsV2 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: InstantPaymentParametersV2 {
            conversion_allowed: true,
            purpose_codes: Some(an("CASH;SALA")),
            formats: vec![descriptor(PAIN_001)],
        },
    }
}

#[test]
fn hkipz_version_1_encodes_canonically() {
    // [Messages C.10.2.9.1.1] kti, SEPA Descriptor, SEPA pain message.
    let order = HkipzV1 { account: kti(), descriptor: descriptor(PAIN_001), document: pain() };
    assert_encodes(&order, 3, None, ORDER_V1);
    assert_decodes(ORDER_V1, &order);
    assert_round_trip::<HkipzV1>(ORDER_V1);
}

#[test]
fn hkipz_version_2_allows_the_conversion_into_a_standard_transfer() {
    // [Messages C.10.2.9.1.2] Umwandlung nach SEPA-Überweisung zulässig
    // (jn, C) after the document.
    assert_encodes(&order_v2(Some(true)), 3, None, ORDER_V2);
    assert_decodes(ORDER_V2, &order_v2(Some(true)));
    assert_round_trip::<HkipzV2>(ORDER_V2);
}

#[test]
fn hkipz_version_2_without_the_flag_ends_with_the_document() {
    // [Messages C.10.2.9.1.2] the flag has status N (not allowed) where the
    // BPD do not allow the conversion; [Formals H.1.5] the empty last
    // element is cut.
    let bytes = concat!("HKIPZ:3:2+", account_wire!(), "+", schema_wire!(), "+", pain_wire!(), "'").as_bytes();
    assert_encodes(&order_v2(None), 3, None, bytes);
    assert_decodes(bytes, &order_v2(None));
}

#[test]
fn hkipz_table() {
    // [Messages C.10.2.9.1.1, C.10.2.9.1.2] kti, descriptor and document M;
    // the flag jn [Formals B.4.2].
    missing::<HkipzV2>(&[
        (concat!("HKIPZ:3:2++", schema_wire!(), "+", pain_wire!(), "+J'").as_bytes(), "account"),
        (concat!("HKIPZ:3:2+", account_wire!(), "++", pain_wire!(), "+J'").as_bytes(), "descriptor"),
        (concat!("HKIPZ:3:2+", account_wire!(), "+", schema_wire!(), "++J'").as_bytes(), "document"),
    ]);
    missing::<HkipzV1>(&[(concat!("HKIPZ:3:1+", account_wire!(), "+", schema_wire!(), "'").as_bytes(), "document")]);
    malformed::<HkipzV2>(&[
        (
            concat!("HKIPZ:3:2+", account_wire!(), "+", schema_wire!(), "+", pain_wire!(), "+j'").as_bytes(),
            "allow_conversion",
        ),
        (concat!("HKIPZ:3:2+", account_wire!(), "+", schema_wire!(), "+<Document/>+J'").as_bytes(), "document"),
    ]);
}

#[test]
fn hiipz_version_1_answers_with_id_cancellation_code_and_status() {
    // [Messages C.10.2.9.1.1] Auftragsidentifikation M, SEPA-C-Code O (1 to
    // 4), Status SEPA-Auftrag O (1 to 9); here Reversal, in progress.
    let bytes = b"HIIPZ:4:1:3+INSTANT-0001+1+3'";
    let expected = HiipzV1 {
        order_id: an("INSTANT-0001"),
        cancellation: Some(CancellationCode::Reversal),
        status: Some(SepaOrderStatus::InProgress),
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HiipzV1>(bytes);
}

#[test]
fn hiipz_version_2_answers_an_executed_payment() {
    // [Messages C.10.2.9.1.2] Recall, status 7 "Auftrag ausgeführt; Geld für
    // den Zahlungsempfänger verfügbar".
    let executed = answer_v2(Some(CancellationCode::Recall), Some(SepaOrderStatus::Executed));
    assert_encodes(&executed, 4, Some(3), b"HIIPZ:4:2:3+INSTANT-0001+4+7'");
    assert_decodes(b"HIIPZ:4:2:3+INSTANT-0001+4+7'", &executed);
    assert_decodes(b"HIIPZ:4:2:3+INSTANT-0001'", &answer_v2(None, None));
    assert_round_trip::<HiipzV2>(b"HIIPZ:4:2:3+INSTANT-0001++6'");
}

#[test]
fn hiipz_version_2_allows_only_delete_and_recall() {
    // [Messages C.10.2.9.1.2] SEPA-C-Code "3, 4" (version 1: "1, 2, 3, 4").
    malformed::<HiipzV2>(&[
        (b"HIIPZ:4:2:3+INSTANT-0001+1+7'", "cancellation"),
        (b"HIIPZ:4:2:3+INSTANT-0001+2'", "cancellation"),
    ]);
    for code in [CancellationCode::Reversal, CancellationCode::Revocation] {
        assert_encode_fails(&answer_v2(Some(code), None), EncodeError::Invalid { field: "cancellation" });
    }
}

#[test]
fn hiipz_table() {
    // [Messages C.10.2.9.1.2] Auftragsidentifikation an ..99 M; the codes of
    // [Messages D "SEPA-C-Code", "Status SEPA-Auftrag"].
    missing::<HiipzV2>(&[(b"HIIPZ:4:2:3++4+7'", "order_id")]);
    missing::<HiipzV1>(&[(b"HIIPZ:4:1:3++1+3'", "order_id")]);
    malformed::<HiipzV2>(&[
        (b"HIIPZ:4:2:3+INSTANT-0001+5'", "cancellation"),
        (b"HIIPZ:4:2:3+INSTANT-0001+4+0'", "status"),
        (b"HIIPZ:4:2:3+INSTANT-0001+4+A'", "status"),
    ]);
    too_long::<HiipzV2>(format!("HIIPZ:4:2:3+{}+4+7'", "9".repeat(100)).as_bytes());
}

#[test]
fn hiipzs_version_1_lists_purpose_codes_and_schemas() {
    // [Messages C.10.2.9.1.1] D.6 elements and Parameter SEPA-Instant
    // Payment Zahlung #1 [Messages D]: Zulässige Purpose Codes an ..4096 O,
    // Unterstützte SEPA-Datenformate an ..256 O ..9.
    let bytes = concat!("HIIPZS:23:1:4+1+1+0+CASH;SALA:", schema_wire!(), "'").as_bytes();
    let parameters =
        InstantPaymentParametersV1 { purpose_codes: Some(an("CASH;SALA")), formats: vec![descriptor(PAIN_001)] };
    let expected = HiipzsV1 { parameters, ..parameters_v1_without_group() };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HiipzsV1>(bytes);
}

fn parameters_v1_without_group() -> HiipzsV1 {
    let parameters = InstantPaymentParametersV1 { purpose_codes: None, formats: vec![] };
    HiipzsV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters }
}

#[test]
fn hiipzs_version_1_without_purpose_codes_and_schemas() {
    // [Messages D] both elements of the group are O: a bank without them
    // sends only the D.6 elements [Formals H.1.5], and HISPAS applies.
    assert_decodes(b"HIIPZS:23:1:4+1+1+0'", &parameters_v1_without_group());
    assert_encodes(&parameters_v1_without_group(), 23, Some(4), b"HIIPZS:23:1:4+1+1+0'");
}

#[test]
fn hiipzs_version_2_adds_the_conversion_allowance() {
    // [Messages D "Parameter SEPA-Instant Payment Zahlung" #2] Umwandlung
    // nach SEPA-Überweisung zulässig erlaubt jn M first.
    assert_encodes(&parameters_v2(), 23, Some(4), PARAMETERS_V2);
    assert_decodes(PARAMETERS_V2, &parameters_v2());
    let two_schemas =
        concat!("HIIPZS:23:2:4+1+1+0+N::urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.03:", schema_wire!(), "'");
    assert_round_trip::<HiipzsV2>(two_schemas.as_bytes());
}

#[test]
fn hiipzs_table() {
    // [Formals D.6] max_orders, min_signatures, security_class M; [Messages
    // D] the allowance M, purpose codes an ..4096, schemas an ..256.
    missing::<HiipzsV2>(&[
        (concat!("HIIPZS:23:2:4++1+0+J:CASH;SALA:", schema_wire!(), "'").as_bytes(), "max_orders"),
        (b"HIIPZS:23:2:4+1+1+0+:CASH;SALA'", "parameters"),
        (b"HIIPZS:23:2:4+1+1+0'", "parameters"),
    ]);
    malformed::<HiipzsV2>(&[(b"HIIPZS:23:2:4+1+1+0+X:CASH;SALA'", "parameters")]);
    too_long::<HiipzsV2>(format!("HIIPZS:23:2:4+1+1+0+J:{}'", "A".repeat(4097)).as_bytes());
    too_long::<HiipzsV2>(format!("HIIPZS:23:2:4+1+1+0+J::{}'", "u".repeat(257)).as_bytes());
}

fn generated_answer(generator: &mut Generator) -> HiipzV2 {
    HiipzV2 {
        order_id: generated::an(generator),
        cancellation: *generator.pick(&[None, Some(CancellationCode::Delete), Some(CancellationCode::Recall)]),
        status: generated::optional(generator, |generator| generator.pick(SepaOrderStatus::CODES).0),
    }
}

fn generated_parameters(generator: &mut Generator) -> HiipzsV2 {
    let parameters = InstantPaymentParametersV2 {
        conversion_allowed: generator.one_in(2),
        purpose_codes: generated::optional(generator, |generator| an(&generated::text(generator, 60))),
        formats: schemas(generator),
    };
    HiipzsV2 { max_orders: num(generator.below(1000) as u64), parameters, ..parameters_v2() }
}

#[test]
fn generated_instant_payments_survive_encode_and_decode() {
    // [ARCHITECTURE §17] decode(encode(x)) == x for the newest versions.
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let order = HkipzV2 {
            account: generated::kti(&mut generator),
            descriptor: schema(&mut generator),
            document: generated::bytes(&mut generator, 120),
            allow_conversion: flag(&mut generator),
        };
        assert_value_round_trip(&order, seed);
        assert_value_round_trip(&generated_answer(&mut generator), seed);
        assert_value_round_trip(&generated_parameters(&mut generator), seed);
    }
}
