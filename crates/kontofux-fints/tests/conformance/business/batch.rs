//! [Messages C.10.3.1.1] SEPA-Sammelüberweisung einreichen: HKCCM and
//! HICCMS version 1. The bank answers without a data segment, so there is
//! no response type (no HICCM).

use kontofux_fints::v3::segment::business::batch::{BatchTransferParameters, Hiccms, HiccmsV1, Hkccm, HkccmV1};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::transfer::payments::{CASES, account_wire, amount, assert_rows, flag, pain_wire, schema, schema_wire};
use super::values::{PAIN_001, assert_value_round_trip, descriptor, eur, generated, kti, pain, segment_row};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// The canonical batch: a control sum of 1500 EUR, no Einzelbuchung
/// gewünscht (deprecated, Messages D), pain.001.001.09.
const ORDER: &[u8] =
    concat!("HKCCM:3:1+", account_wire!(), "+1500,:EUR++", schema_wire!(), "+", pain_wire!(), "'").as_bytes();
const PARAMETERS: &[u8] = b"HICCMS:22:1:4+1+1+0+1000:J:J'";

fn order() -> HkccmV1 {
    HkccmV1 {
        account: kti(),
        control_sum: Some(eur(1500, 0)),
        single_booking: None,
        descriptor: descriptor(PAIN_001),
        document: pain(),
    }
}

fn parameters(max_transactions: u64, control_sum_required: bool, single_booking_allowed: bool) -> HiccmsV1 {
    HiccmsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: BatchTransferParameters {
            max_transactions: num(max_transactions),
            control_sum_required,
            single_booking_allowed,
        },
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    // [Messages C.10.3.1.1] "Kennung", "Version", "Sender".
    assert_rows(&[
        (segment_row::<HkccmV1>(), "HKCCM", 1, Role::Request),
        (segment_row::<HiccmsV1>(), "HICCMS", 1, Role::Parameter),
    ]);
}

#[test]
fn hkccm_encodes_canonically() {
    // [Messages C.10.3.1.1] kti, Summenfeld, Einzelbuchung gewünscht (empty,
    // its position kept [Formals H.1.5]), SEPA Descriptor, SEPA pain message.
    assert_encodes(&order(), 3, None, ORDER);
    assert_decodes(ORDER, &order());
    assert_round_trip::<HkccmV1>(ORDER);
}

#[test]
fn hkccm_with_single_booking_and_without_control_sum() {
    // [Messages C.10.3.1.1] Einzelbuchung gewünscht jn O where the BPD allow
    // it; Summenfeld O where the BPD do not require it.
    let bytes = concat!("HKCCM:3:1+", account_wire!(), "++J+", schema_wire!(), "+", pain_wire!(), "'");
    let expected = HkccmV1 { control_sum: None, single_booking: Some(true), ..order() };
    assert_encodes(&expected, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &expected);
    assert_round_trip::<HkccmV1>(bytes.as_bytes());
}

#[test]
fn hkccm_table() {
    // [Messages C.10.3.1.1] kti, descriptor, document M; btg [Messages B.1]
    // with wrt and cur [Formals B.4.1, B.4.2]; jn [B.4.2].
    missing::<HkccmV1>(&[
        (concat!("HKCCM:3:1++1500,:EUR++", schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HKCCM:3:1+", account_wire!(), "+1500,:EUR+++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HKCCM:3:1+", account_wire!(), "+1500,:EUR++", schema_wire!(), "'").as_bytes(), "document"),
    ]);
    malformed::<HkccmV1>(&[
        (
            concat!("HKCCM:3:1+", account_wire!(), "+1500:EUR++", schema_wire!(), "+", pain_wire!(), "'").as_bytes(),
            "control_sum",
        ),
        (
            concat!("HKCCM:3:1+", account_wire!(), "+1500,:eur++", schema_wire!(), "+", pain_wire!(), "'").as_bytes(),
            "control_sum",
        ),
        (
            concat!("HKCCM:3:1+", account_wire!(), "++X+", schema_wire!(), "+", pain_wire!(), "'").as_bytes(),
            "single_booking",
        ),
        (concat!("HKCCM:3:1+", account_wire!(), "+++", schema_wire!(), "+<Document/>'").as_bytes(), "document"),
    ]);
}

#[test]
fn hkccm_refuses_a_negative_control_sum() {
    // [Messages D "Summenfeld"] the sum of the amounts (<CtrlSum>); [Formals
    // B.4.1] float follows num: digits only, no sign.
    let negative = HkccmV1 { control_sum: Some(eur(-1500, 0)), ..order() };
    assert_encode_fails(&negative, EncodeError::Invalid { field: "control_sum" });
}

#[test]
fn hiccms_names_the_batch_parameters() {
    // [Messages D "Parameter SEPA-Sammelüberweisung"] Maximale Anzahl
    // CreditTransferTransactionInformation num ..7, Summenfeld benötigt jn,
    // Einzelbuchung erlaubt jn, all M.
    assert_encodes(&parameters(1000, true, true), 22, Some(4), PARAMETERS);
    assert_decodes(PARAMETERS, &parameters(1000, true, true));
    assert_round_trip::<HiccmsV1>(PARAMETERS);
}

#[test]
fn hiccms_zero_means_no_limit() {
    // [Messages D "Maximale Anzahl CreditTransferTransactionInformation"]
    // "Für eine unbegrenzte Anzahl ist der Wert „0“ einzustellen."
    assert_decodes(b"HICCMS:22:1:4+1+1+0+0:N:N'", &parameters(0, false, false));
}

#[test]
fn hiccms_table() {
    // [Formals D.6] the three elements M; [Messages D] the group's three
    // elements M.
    missing::<HiccmsV1>(&[
        (b"HICCMS:22:1:4+1+1++1000:J:J'", "security_class"),
        (b"HICCMS:22:1:4+1+1+0'", "parameters"),
        (b"HICCMS:22:1:4+1+1+0+1000:J'", "parameters"),
        (b"HICCMS:22:1:4+1+1+0+:J:J'", "parameters"),
    ]);
    malformed::<HiccmsV1>(&[
        (b"HICCMS:22:1:4+1+1+0+12345678:J:J'", "parameters"),
        (b"HICCMS:22:1:4+1+1+0+1000:Y:J'", "parameters"),
        (b"HICCMS:22:1:4+1+1+0+1000:J:n'", "parameters"),
    ]);
}

#[test]
fn generated_batches_survive_encode_and_decode() {
    // [ARCHITECTURE §17] decode(encode(x)) == x.
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let order = HkccmV1 {
            account: generated::kti(&mut generator),
            control_sum: generated::optional(&mut generator, amount),
            single_booking: flag(&mut generator),
            descriptor: schema(&mut generator),
            document: generated::bytes(&mut generator, 120),
        };
        assert_value_round_trip(&order, seed);
        let max = generator.below(10_000_000) as u64;
        assert_value_round_trip(&parameters(max, generator.one_in(2), generator.one_in(2)), seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1] version 1 only.
    assert_eq!((Hkccm::ID, Hkccm::IMPLEMENTED), (HkccmV1::ID, [1].as_slice()));
    assert_eq!((Hiccms::ID, Hiccms::IMPLEMENTED), (HiccmsV1::ID, [1].as_slice()));
}
