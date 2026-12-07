//! [Messages C.10.3.5.1.1] HKIPM, HIIPM and HIIPMS version 1,
//! [C.10.3.5.1.2] version 2.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::instant::{
    CancellationCode, HiipmV1, HiipmV2, HiipmsV1, HiipmsV2, HkipmV1, HkipmV2, InstantBatchParametersV1,
    InstantBatchParametersV2,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use crate::business::transfer::payments::{CASES, account_wire, amount, flag, pain_wire, schema, schema_wire, schemas};
use crate::business::values::{PAIN_001, assert_value_round_trip, descriptor, eur, generated, kti, pain};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

const ORDER_V2: &[u8] =
    concat!("HKIPM:3:2+", account_wire!(), "+1500,:EUR+", schema_wire!(), "+", pain_wire!(), "+J'").as_bytes();
const PARAMETERS_V2: &[u8] = concat!("HIIPMS:24:2:4+1+1+0+1000:J:J:CASH;SALA:", schema_wire!(), "'").as_bytes();

fn order_v2() -> HkipmV2 {
    HkipmV2 {
        account: kti(),
        control_sum: Some(eur(1500, 0)),
        descriptor: descriptor(PAIN_001),
        document: pain(),
        allow_conversion: Some(true),
    }
}

fn answer_v2(cancellation: Option<CancellationCode>) -> HiipmV2 {
    HiipmV2 { order_id: an("INSTANT-BATCH-0001"), cancellation }
}

fn parameters_v2() -> HiipmsV2 {
    HiipmsV2 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: InstantBatchParametersV2 {
            max_transactions: num(1000),
            control_sum_required: true,
            conversion_allowed: true,
            purpose_codes: Some(an("CASH;SALA")),
            formats: vec![descriptor(PAIN_001)],
        },
    }
}

#[test]
fn hkipm_version_1_carries_the_control_sum() {
    // [Messages C.10.3.5.1.1] kti, Summenfeld btg (C), SEPA Descriptor, SEPA
    // pain message; 1500,:EUR [Messages B.1].
    let bytes = concat!("HKIPM:3:1+", account_wire!(), "+1500,:EUR+", schema_wire!(), "+", pain_wire!(), "'");
    let expected =
        HkipmV1 { account: kti(), control_sum: Some(eur(1500, 0)), descriptor: descriptor(PAIN_001), document: pain() };
    assert_encodes(&expected, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &expected);
    assert_round_trip::<HkipmV1>(bytes.as_bytes());
}

#[test]
fn hkipm_version_2_encodes_canonically() {
    // [Messages C.10.3.5.1.2] the conversion flag after the document.
    assert_encodes(&order_v2(), 3, None, ORDER_V2);
    assert_decodes(ORDER_V2, &order_v2());
    assert_round_trip::<HkipmV2>(ORDER_V2);
}

#[test]
fn hkipm_without_control_sum_keeps_its_position() {
    // [Messages C.10.3.5.1.2] Summenfeld O where "Summenfeld benötigt" is N;
    // [Formals H.1.5] an empty element before filled ones keeps its
    // separator.
    let bytes = concat!("HKIPM:3:2+", account_wire!(), "++", schema_wire!(), "+", pain_wire!(), "+N'");
    let expected = HkipmV2 { control_sum: None, allow_conversion: Some(false), ..order_v2() };
    assert_encodes(&expected, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &expected);
}

#[test]
fn hkipm_table() {
    // [Messages C.10.3.5.1.2] kti, descriptor, document M; btg [Messages
    // B.1]; jn [Formals B.4.2].
    missing::<HkipmV2>(&[
        (concat!("HKIPM:3:2++1500,:EUR+", schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HKIPM:3:2+", account_wire!(), "+1500,:EUR++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HKIPM:3:2+", account_wire!(), "+1500,:EUR+", schema_wire!(), "'").as_bytes(), "document"),
    ]);
    malformed::<HkipmV2>(&[
        (
            concat!("HKIPM:3:2+", account_wire!(), "+1500:EUR+", schema_wire!(), "+", pain_wire!(), "'").as_bytes(),
            "control_sum",
        ),
        (
            concat!("HKIPM:3:2+", account_wire!(), "+1500,:eur+", schema_wire!(), "+", pain_wire!(), "'").as_bytes(),
            "control_sum",
        ),
        (
            concat!("HKIPM:3:2+", account_wire!(), "++", schema_wire!(), "+", pain_wire!(), "+X'").as_bytes(),
            "allow_conversion",
        ),
    ]);
    missing::<HkipmV1>(&[(concat!("HKIPM:3:1+", account_wire!(), "++", schema_wire!(), "'").as_bytes(), "document")]);
}

#[test]
fn hkipm_refuses_a_negative_control_sum() {
    // [Formals B.4.1] float follows num: digits only, no sign.
    let negative = HkipmV2 { control_sum: Some(eur(-1500, 0)), ..order_v2() };
    assert_encode_fails(&negative, EncodeError::Invalid { field: "control_sum" });
}

#[test]
fn hiipm_answers_with_the_order_id() {
    // [Messages C.10.3.5.1.1, C.10.3.5.1.2] Auftragsidentifikation M,
    // SEPA-C-Code O "3, 4".
    assert_encodes(&answer_v2(Some(CancellationCode::Recall)), 4, Some(3), b"HIIPM:4:2:3+INSTANT-BATCH-0001+4'");
    assert_decodes(b"HIIPM:4:2:3+INSTANT-BATCH-0001+4'", &answer_v2(Some(CancellationCode::Recall)));
    let version_1 = HiipmV1 { order_id: an("INSTANT-BATCH-0001"), cancellation: Some(CancellationCode::Delete) };
    assert_decodes(b"HIIPM:4:1:3+INSTANT-BATCH-0001+3'", &version_1);
    assert_round_trip::<HiipmV1>(b"HIIPM:4:1:3+INSTANT-BATCH-0001'");
}

#[test]
fn hiipm_table() {
    // [Messages C.10.3.5.1.1, C.10.3.5.1.2] SEPA-C-Code "3, 4" in both
    // versions; Auftragsidentifikation an ..99.
    missing::<HiipmV2>(&[(b"HIIPM:4:2:3++4'", "order_id")]);
    malformed::<HiipmV2>(&[(b"HIIPM:4:2:3+INSTANT-BATCH-0001+1'", "cancellation")]);
    malformed::<HiipmV1>(&[(b"HIIPM:4:1:3+INSTANT-BATCH-0001+2'", "cancellation")]);
    assert_encode_fails(&answer_v2(Some(CancellationCode::Revocation)), EncodeError::Invalid { field: "cancellation" });
    too_long::<HiipmV2>(format!("HIIPM:4:2:3+{}'", "B".repeat(100)).as_bytes());
}

#[test]
fn hiipms_version_1_without_purpose_codes() {
    // [Messages D "Parameter SEPA-Instant Payment Sammelzahlung" #1] maximum
    // number, Summenfeld benötigt, purpose codes (empty), schemas.
    let bytes = concat!("HIIPMS:24:1:4+1+1+0+1000:J::", schema_wire!(), "'").as_bytes();
    let parameters = InstantBatchParametersV1 {
        max_transactions: num(1000),
        control_sum_required: true,
        purpose_codes: None,
        formats: vec![descriptor(PAIN_001)],
    };
    let expected =
        HiipmsV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HiipmsV1>(bytes);
}

#[test]
fn hiipms_version_2_adds_the_conversion_allowance() {
    // [Messages D "Parameter SEPA-Instant Payment Sammelzahlung" #2]
    // Umwandlung nach SEPA-Überweisung zulässig erlaubt after Summenfeld
    // benötigt.
    assert_encodes(&parameters_v2(), 24, Some(4), PARAMETERS_V2);
    assert_decodes(PARAMETERS_V2, &parameters_v2());
    assert_round_trip::<HiipmsV2>(b"HIIPMS:24:2:4+1+1+0+0:N:N'");
}

#[test]
fn hiipms_table() {
    // [Messages D] maximum number num ..7 M, the two flags jn M.
    missing::<HiipmsV2>(&[
        (b"HIIPMS:24:2:4+1+1+0+:J:J'", "parameters"),
        (b"HIIPMS:24:2:4+1+1+0+1000:J'", "parameters"),
        (b"HIIPMS:24:2:4+1+1+0'", "parameters"),
    ]);
    malformed::<HiipmsV2>(&[
        (b"HIIPMS:24:2:4+1+1+0+12345678:J:J'", "parameters"),
        (b"HIIPMS:24:2:4+1+1+0+01000:J:J'", "parameters"),
        (b"HIIPMS:24:2:4+1+1+0+1000:J:X'", "parameters"),
    ]);
    too_long::<HiipmsV2>(format!("HIIPMS:24:2:4+1+1+0+1000:J:J:{}'", "A".repeat(4097)).as_bytes());
}

fn generated_parameters(generator: &mut Generator) -> HiipmsV2 {
    let parameters = InstantBatchParametersV2 {
        max_transactions: num(generator.below(10_000_000) as u64),
        control_sum_required: generator.one_in(2),
        conversion_allowed: generator.one_in(2),
        purpose_codes: generated::optional(generator, |generator| an(&generated::text(generator, 60))),
        formats: schemas(generator),
    };
    HiipmsV2 { parameters, ..parameters_v2() }
}

#[test]
fn generated_instant_batches_survive_encode_and_decode() {
    // [ARCHITECTURE §17] decode(encode(x)) == x for the newest versions.
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let order = HkipmV2 {
            account: generated::kti(&mut generator),
            control_sum: generated::optional(&mut generator, amount),
            descriptor: schema(&mut generator),
            document: generated::bytes(&mut generator, 120),
            allow_conversion: flag(&mut generator),
        };
        assert_value_round_trip(&order, seed);
        let cancellation = *generator.pick(&[None, Some(CancellationCode::Delete), Some(CancellationCode::Recall)]);
        assert_value_round_trip(&HiipmV2 { order_id: generated::an(&mut generator), cancellation }, seed);
        assert_value_round_trip(&generated_parameters(&mut generator), seed);
    }
}
