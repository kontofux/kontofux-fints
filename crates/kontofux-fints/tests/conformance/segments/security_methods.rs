//! [Formals D.4] HISHV version 3: the security methods a bank supports,
//! [Formals G "Unterstützte Sicherheitsverfahren"] DEG version 3.

use kontofux_fints::v3::segment::parameters::{HishvV3, SupportedSecurityMethod};
use kontofux_fints::v3::segment::security::SecurityMethodCode;

use super::{malformed, missing};
use crate::support::segments::{assert_decodes, assert_encodes, assert_round_trip, num};

fn method(method: SecurityMethodCode, versions: &[u64]) -> SupportedSecurityMethod {
    SupportedSecurityMethod { method, versions: versions.iter().map(|version| num(*version)).collect() }
}

#[test]
fn hishv_example_of_the_specification() {
    // [Formals H "Beispiele", BPD] "HISHV:5:3:7+N+RDH:3'": no mixing, RDH
    // version 3.
    let expected = HishvV3 { mixing_allowed: false, methods: vec![method(SecurityMethodCode::Rdh, &[3])] };
    assert_decodes(b"HISHV:5:3:7+N+RDH:3'", &expected);
    assert_round_trip::<HishvV3>(b"HISHV:5:3:7+N+RDH:3'");
}

#[test]
fn hishv_of_a_pin_tan_bank() {
    // [PINTAN B.9.1] a PIN/TAN bank announces `PIN:1`; the golden exchanges
    // carry exactly this segment (tests/vectors/dialogs/anonymous).
    let expected = HishvV3 { mixing_allowed: false, methods: vec![method(SecurityMethodCode::Pin, &[1])] };
    assert_encodes(&expected, 7, Some(3), b"HISHV:7:3:3+N+PIN:1'");
}

#[test]
fn hishv_with_several_methods_and_versions() {
    // [Formals D.4] "Unterstützte Sicherheitsverfahren" 1..9, each with 1..9
    // versions [Formals G]. Built from the table.
    let bytes: &[u8] = b"HISHV:5:3:3+J+RAH:9:10+PIN:1:2'";
    let expected = HishvV3 {
        mixing_allowed: true,
        methods: vec![method(SecurityMethodCode::Rah, &[9, 10]), method(SecurityMethodCode::Pin, &[1, 2])],
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HishvV3>(bytes);
}

#[test]
fn hishv_table() {
    // [Formals D.4] Mischung zulässig `jn` M; Unterstützte Sicherheitsverfahren
    // M; [G] Sicherheitsverfahren `code 3` (DDV, RAH, RDH, PIN) M, Version
    // `num ..3` M.
    missing::<HishvV3>(&[
        (b"HISHV:5:3:3++PIN:1'", "mixing_allowed"),
        (b"HISHV:5:3:3+N'", "methods"),
        (b"HISHV:5:3:3+N+PIN'", "methods"),
    ]);
    malformed::<HishvV3>(&[
        (b"HISHV:5:3:3+X+PIN:1'", "mixing_allowed"),
        (b"HISHV:5:3:3+N+XYZ:1'", "methods"),
        (b"HISHV:5:3:3+N+PIN:1000'", "methods"),
        (b"HISHV:5:3:3+N+PIN:01'", "methods"),
    ]);
}
