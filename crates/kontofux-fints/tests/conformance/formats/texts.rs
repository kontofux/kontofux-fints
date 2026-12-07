//! [Formals B.4.1] `an` and `txt`, [B.4.2] `id`, [B.1] the character set.

use kontofux_fints::types::{DialogId, InvalidReason, UserId};
use kontofux_fints::v3::segment::element::{An, Element, ElementError, Txt};
use kontofux_fints::v3::wire::RawValue;

use super::{decodes, encodes, rejects};
use crate::support::segments::an;

#[test]
fn an_takes_iso_8859_1_text() {
    // [Formals B.1] "Z.Zt. ist lediglich Codeset 1 (Latin 1) zugelassen."
    decodes::<An<20>>(b"Ernst M\xFCller", an("Ernst Müller"));
    encodes(&an::<20>("Ernst Müller"), b"Ernst M\xFCller");
}

#[test]
fn an_refuses_line_breaks() {
    // [Formals B.4.1] "an: Es gilt der FinTS-Basiszeichensatz ohne die
    // Zeichen CR und LF."
    rejects::<An<20>>(b"zwei\r\nZeilen", ElementError::InvalidCharacter);
    rejects::<An<20>>(b"zwei\nZeilen", ElementError::InvalidCharacter);
    assert_eq!(An::<20>::new("zwei\nZeilen").unwrap_err().reason(), InvalidReason::InvalidCharacter);
}

#[test]
fn txt_allows_line_breaks() {
    // [Formals B.4.1] "txt: Es gilt der vollständige FinTS-Basiszeichensatz."
    decodes::<Txt<20>>(b"zwei\r\nZeilen", Txt::new("zwei\r\nZeilen").unwrap());
}

#[test]
fn the_maximum_length_counts_characters_before_escaping() {
    // [Formals B.3.3] "..N" is a maximum; the length refers to the
    // representation before escaping: "a+b+c" is 5 characters, 8 on the wire.
    decodes::<An<5>>(b"a+b+c", an("a+b+c"));
    rejects::<An<5>>(b"abcdef", ElementError::TooLong { max: 5 });
}

#[test]
fn a_shorter_value_than_the_maximum_is_fine() {
    // [Formals B.3.3] "In diesem Fall darf das eingestellte Datenelement auch
    // eine geringere Länge aufweisen."
    decodes::<An<35>>(b"x", an("x"));
}

#[test]
fn id_is_alphanumeric_up_to_30() {
    // [Formals B.4.2] "Identifikation id an ..30"
    decodes::<UserId>(b"testuser", UserId::new("testuser").unwrap());
    rejects::<UserId>(&[b'x'; 31], ElementError::TooLong { max: 30 });
    decodes::<DialogId>(b"DIALOG0001", DialogId::new("DIALOG0001").unwrap());
}

#[test]
fn binary_data_is_not_text() {
    // [Formals B.4.1] bin is a format of its own.
    assert_eq!(An::<5>::decode(&RawValue::Binary(b"abc")), Err(ElementError::UnexpectedBinary));
}

#[test]
fn characters_outside_iso_8859_1_cannot_be_written() {
    // [Formals B.1] ISO 8859-1 only; [ARCHITECTURE §4] no silent replacement.
    assert_eq!(An::<5>::new("€").unwrap_err().reason(), InvalidReason::InvalidCharacter);
}
