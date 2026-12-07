//! [Formals B.4.1] `num`, `dig` and `float`, [B.4.2] `wrt`, and the fixed
//! digit lengths of return codes and the message size.

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::Decimal;
use kontofux_fints::v3::segment::admin::MessageSize;
use kontofux_fints::v3::segment::element::{Dig, ElementError, Num};

use super::{decodes, encode_fails, encodes, refused, rejects};
use crate::support::segments::num;

fn decimal(mantissa: i64, scale: u8) -> Decimal {
    Decimal::new(mantissa, scale).unwrap()
}

#[test]
fn num_is_digits_without_leading_zeros() {
    // [Formals B.4.1] "num: Zulässig sind lediglich die Ziffern '0' bis '9'.
    // Führende Nullen sind nicht zugelassen."
    decodes::<Num<4>>(b"4711", num(4711));
    decodes::<Num<4>>(b"0", num(0));
    rejects::<Num<4>>(b"0815", ElementError::LeadingZero);
    rejects::<Num<4>>(b"12a", ElementError::InvalidCharacter);
    rejects::<Num<4>>(b"-1", ElementError::InvalidCharacter);
    rejects::<Num<4>>(b"12345", ElementError::TooLong { max: 4 });
    encodes(&num::<4>(4711), b"4711");
    encodes(&num::<4>(0), b"0");
}

#[test]
fn dig_keeps_leading_zeros() {
    // [Formals B.4.1] "dig: Führende Nullen sind zugelassen."
    decodes::<Dig<4>>(b"0815", Dig::new("0815").unwrap());
    rejects::<Dig<4>>(b"08a5", ElementError::InvalidCharacter);
    rejects::<Dig<4>>(b"08150", ElementError::TooLong { max: 4 });
    encodes(&Dig::<4>::new("0815").unwrap(), b"0815");
}

#[test]
fn a_return_code_has_exactly_four_digits() {
    // [Formals G "Rückmeldung"] Rückmeldungscode dig 4 (fixed length, B.3.3).
    decodes(b"0010", ReturnCode::new(10).unwrap());
    rejects::<ReturnCode>(b"10", ElementError::WrongLength { expected: 4 });
    encodes(&ReturnCode::new(20).unwrap(), b"0020");
}

#[test]
fn the_message_size_has_twelve_digits() {
    // [Formals B.5.2] Nachrichtengröße dig 12; [G] "Das DE ist mit führenden
    // Nullen auf die vorgegebene feste Länge aufzufüllen."
    decodes(b"000000000319", MessageSize::new(319).unwrap());
    rejects::<MessageSize>(b"319", ElementError::WrongLength { expected: 12 });
    encodes(&MessageSize::new(319).unwrap(), b"000000000319");
}

#[test]
fn float_values_have_a_mandatory_comma() {
    // [Formals B.4.1] float: examples "100,", "100,2", "4567,89", "0,", "0,5".
    let cases: &[(&[u8], Decimal)] = &[
        (b"100,", decimal(100, 0)),
        (b"100,2", decimal(1002, 1)),
        (b"4567,89", decimal(456_789, 2)),
        (b"0,", decimal(0, 0)),
        (b"0,5", decimal(5, 1)),
    ];
    for (wire, value) in cases {
        decodes(wire, *value);
        encodes(value, wire);
    }
}

#[test]
fn float_values_are_written_in_shortest_form() {
    // [Formals B.4.1] "Nachkommastellen mit dem Wert 0 sind von rechts zu
    // kürzen": 100,00 -> 100, and 100,20 -> 100,2.
    encodes(&decimal(10_000, 2), b"100,");
    encodes(&decimal(10_020, 2), b"100,2");
}

#[test]
fn trailing_fraction_zeros_are_read_as_the_same_value() {
    // [Formals B.4.1] the rule binds the writer; the value is unambiguous.
    // Decoded values are in shortest form (types::Decimal).
    decodes(b"100,00", decimal(100, 0));
    decodes(b"100,20", decimal(1002, 1));
}

#[test]
fn malformed_float_values_are_refused() {
    // [Formals B.4.1] at least one integer digit, no leading zeros except
    // below 1, a mandatory comma, no thousands separator, no sign.
    rejects::<Decimal>(b"0100,5", ElementError::LeadingZero);
    for wire in [&b"100"[..], b",5", b"4.567,89", b"-1,", b"1,2,3", b"1 000,"] {
        refused::<Decimal>(wire);
    }
}

#[test]
fn wrt_has_at_most_15_characters() {
    // [Formals B.4.2] "Wert wrt float ..15", the comma included.
    decodes(b"12345678901234,", decimal(12_345_678_901_234, 0));
    rejects::<Decimal>(b"123456789012345,", ElementError::TooLong { max: 15 });
    encode_fails(&decimal(123_456_789_012_345, 0), ElementError::TooLong { max: 15 });
}

#[test]
fn wrt_cannot_be_negative() {
    // [Formals B.4.1] float allows digits and the comma only; a sign travels
    // in its own element.
    encode_fails(&decimal(-1, 0), ElementError::OutOfRange);
}
