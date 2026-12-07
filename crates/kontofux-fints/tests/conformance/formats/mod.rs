//! [Formals B.4] data element formats and [Formals B.3.3] their lengths:
//! `kontofux_fints::v3::segment::element`.
//!
//! Each format is a table of wire values and their meaning or their
//! rejection. Values reach the element codec unescaped (the wire layer
//! removes escapes), so lengths count characters before escaping (B.3.3).

mod codes;
mod dates;
mod numbers;
mod other;
mod texts;

use std::borrow::Cow;
use std::fmt::Debug;

use kontofux_fints::v3::segment::element::{Element, ElementError};
use kontofux_fints::v3::wire::RawValue;

use crate::support::wire::show;

/// A text value.
fn text(bytes: &[u8]) -> RawValue<'_> {
    RawValue::Text(Cow::Borrowed(bytes))
}

/// `wire` (a text value) decodes to `expected`.
fn decodes<T: Element + PartialEq + Debug>(wire: &[u8], expected: T) {
    assert_eq!(T::decode(&text(wire)), Ok(expected), "{}", show(wire));
}

/// `wire` (a text value) is refused with `error`.
fn rejects<T: Element + Debug>(wire: &[u8], error: ElementError) {
    assert_eq!(T::decode(&text(wire)).map(|_| ()), Err(error), "{}", show(wire));
}

/// `wire` (a text value) is refused, for whatever reason of the format.
fn refused<T: Element + Debug>(wire: &[u8]) {
    let result = T::decode(&text(wire));
    assert!(result.is_err(), "{} gave {result:?}", show(wire));
}

/// `value` encodes to the text `wire`.
fn encodes<T: Element>(value: &T, wire: &[u8]) {
    match value.encode() {
        Ok(RawValue::Text(bytes)) => assert_eq!(bytes.as_ref(), wire, "{}", show(&bytes)),
        other => panic!("{other:?} instead of {}", show(wire)),
    }
}

/// Encoding `value` fails with `error`.
fn encode_fails<T: Element + Debug>(value: &T, error: ElementError) {
    assert_eq!(value.encode().map(|_| ()), Err(error), "{value:?}");
}
