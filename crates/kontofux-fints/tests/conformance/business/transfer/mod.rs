//! [Messages C.10.2.1] SEPA-Einzelüberweisung: HKCCS and HICCSS version 1.
//! The bank answers without a data segment, so there is no response type.

pub(super) mod payments;

use kontofux_fints::v3::segment::business::transfer::{Hiccss, HiccssV1, Hkccs, HkccsV1};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{Family, Role, Segment};

use self::payments::{CASES, account_wire, assert_rows, pain_wire, schema, schema_wire};
use super::values::{PAIN_001, assert_value_round_trip, bytes, descriptor, generated, kti, pain, segment_row};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encodes, assert_round_trip, num};

/// The canonical order: the user's account, pain.001.001.09 and the
/// synthetic document.
const ORDER: &[u8] = concat!("HKCCS:3:1+", account_wire!(), "+", schema_wire!(), "+", pain_wire!(), "'").as_bytes();

fn order() -> HkccsV1 {
    HkccsV1 { account: kti(), descriptor: descriptor(PAIN_001), document: pain() }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    // [Messages C.10.2.1] "Kennung", "Version", "Sender"/"Segmentart".
    assert_rows(&[
        (segment_row::<HkccsV1>(), "HKCCS", 1, Role::Request),
        (segment_row::<HiccssV1>(), "HICCSS", 1, Role::Parameter),
    ]);
}

#[test]
fn hkccs_example_of_formals_decodes_with_a_kti() {
    // [Formals H.2.4.2] "HKCCS:4:1+1234567+Depp100200300987654321+urn?:is
    // o?:std?:iso?:20022?:tech?:xsd?:pain.001.001.03+@lll@<SEPA Single
    // Credit Transfer message>'". Its account elements predate version 1:
    // they are replaced by the `kti` of [Messages C.10.2.1], the placeholder
    // by the synthetic document. The escaped descriptor is kept.
    let example = concat!(
        "HKCCS:4:1+",
        account_wire!(),
        "+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.03+",
        pain_wire!(),
        "'"
    );
    let expected = HkccsV1 { descriptor: descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03"), ..order() };
    assert_decodes(example.as_bytes(), &expected);
    assert_round_trip::<HkccsV1>(example.as_bytes());
}

#[test]
fn hkccs_encodes_canonically() {
    // [Messages C.10.2.1] kti, SEPA Descriptor, SEPA pain message; [Formals
    // H.1.3] the descriptor's colons escaped, [H.1.4] the document as
    // `@47@…` with its syntax characters unescaped; [H.1.5] the kti's empty
    // national elements cut.
    assert_encodes(&order(), 3, None, ORDER);
    assert_decodes(ORDER, &order());
    assert_round_trip::<HkccsV1>(ORDER);
}

#[test]
fn hkccs_carries_every_byte_value_of_the_document() {
    // [Formals H.1.4] "Syntaxzeichen, die in binären Daten auftreten, dürfen
    // nicht als solche interpretiert werden."
    let every_byte: Vec<u8> = (0..=255).collect();
    let segment = HkccsV1 { document: bytes(&every_byte), ..order() };
    let mut expected = concat!("HKCCS:3:1+", account_wire!(), "+", schema_wire!(), "+@256@").as_bytes().to_vec();
    expected.extend_from_slice(&every_byte);
    expected.push(b'\'');
    assert_encodes(&segment, 3, None, &expected);
    assert_decodes(&expected, &segment);
}

#[test]
fn hkccs_table() {
    // [Messages C.10.2.1] all three elements M; SEPA Descriptor an ..256,
    // SEPA pain message bin [Formals B.4.1].
    missing::<HkccsV1>(&[
        (concat!("HKCCS:3:1++", schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HKCCS:3:1+", account_wire!(), "++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HKCCS:3:1+", account_wire!(), "+", schema_wire!(), "'").as_bytes(), "document"),
    ]);
    malformed::<HkccsV1>(&[
        // [Formals B.4.1] bin takes binary data only.
        (concat!("HKCCS:3:1+", account_wire!(), "+", schema_wire!(), "+<Document/>'").as_bytes(), "document"),
        // [Messages B.3.2] a national kti whose country is no `ctr` [Formals
        // B.4.2]: three digits.
        (concat!("HKCCS:3:1+::1234567890::DE:12345678+", schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
    ]);
    let long_descriptor = format!("HKCCS:3:1+{}+{}+{}'", account_wire!(), "u".repeat(257), pain_wire!());
    too_long::<HkccsV1>(long_descriptor.as_bytes());
}

#[test]
fn hiccss_has_only_the_elements_of_formals_d6() {
    // [Messages C.10.2.1] "Geschäftsvorfallsspezifische Parameter existieren
    // nicht"; [Formals D.6] the three elements M.
    let expected = HiccssV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_encodes(&expected, 20, Some(4), b"HICCSS:20:1:4+1+1+0'");
    assert_decodes(b"HICCSS:20:1:4+1+1+0'", &expected);
    missing::<HiccssV1>(&[
        (b"HICCSS:20:1:4++1+0'", "max_orders"),
        (b"HICCSS:20:1:4+1++0'", "min_signatures"),
        (b"HICCSS:20:1:4+1+1'", "security_class"),
    ]);
    malformed::<HiccssV1>(&[
        (b"HICCSS:20:1:4+1000+1+0'", "max_orders"),
        (b"HICCSS:20:1:4+1+12+0'", "min_signatures"),
        (b"HICCSS:20:1:4+1+1+5'", "security_class"),
    ]);
}

#[test]
fn generated_orders_survive_encode_and_decode() {
    // [ARCHITECTURE §17] decode(encode(x)) == x.
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let segment = HkccsV1 {
            account: generated::kti(&mut generator),
            descriptor: schema(&mut generator),
            document: generated::bytes(&mut generator, 120),
        };
        assert_value_round_trip(&segment, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1] version 1 only.
    assert_eq!((Hkccs::ID, Hkccs::IMPLEMENTED), (HkccsV1::ID, [1].as_slice()));
    assert_eq!((Hiccss::ID, Hiccss::IMPLEMENTED), (HiccssV1::ID, [1].as_slice()));
}
