//! Canary values for the redaction test: every table type
//! can be filled with values that a test recognises in a rendered trace.
//! Text rows hold `§` characters, IBANs end in [`IBAN_MARK`]; a row marked
//! `public` holds the plain word `shown` instead.

use std::borrow::Cow;

use super::element::Element;
use crate::v3::wire::RawValue;

/// What a test finds in a trace if a text value leaked.
pub(crate) const TEXT_MARK: char = '§';

/// What a test finds in a trace if an IBAN leaked: the account part of
/// [`IBAN`].
pub(crate) const IBAN_MARK: &str = "0532013000";

/// A valid IBAN that ends in [`IBAN_MARK`].
const IBAN: &[u8] = b"DE89370400440532013000";

/// `§` six times, in ISO 8859-1.
const TEXT: &[u8] = b"\xA7\xA7\xA7\xA7\xA7\xA7";

/// Values that the element types without free text accept, tried in order.
const OTHERS: &[&[u8]] = &[
    b"1",
    b"J",
    b"20260115",
    b"120000",
    b"EUR",
    b"280",
    b"1,5",
    b"0020",
    b"912",
    b"HKXYZ",
    IBAN,
    b"COBADEFFXXX",
    b"000000000001",
    b"3,2",
    b"DE",
    b"9999",
    b"C",
    b"00",
];

/// A value of a table type made of canaries.
pub(crate) trait Canary: Sized {
    /// The canary value.
    fn canary() -> Self;

    /// The value of a row marked `public`: free text without canaries.
    fn shown() -> Self {
        Self::canary()
    }
}

impl<E: Element> Canary for E {
    fn canary() -> Self {
        first_decoding(TEXT)
    }

    fn shown() -> Self {
        first_decoding(b"shown")
    }
}

impl<T: Canary> Canary for Option<T> {
    fn canary() -> Self {
        Some(T::canary())
    }

    fn shown() -> Self {
        Some(T::shown())
    }
}

impl<T: Canary> Canary for Vec<T> {
    fn canary() -> Self {
        vec![T::canary()]
    }

    fn shown() -> Self {
        vec![T::shown()]
    }
}

/// The first of `first`, the [`OTHERS`] and binary data that `E` reads.
#[allow(clippy::panic, reason = "a test fixture: every element type must have a canary")]
fn first_decoding<E: Element>(first: &[u8]) -> E {
    let texts = std::iter::once(first).chain(OTHERS.iter().copied()).map(|bytes| RawValue::Text(Cow::Borrowed(bytes)));
    let mut candidates = texts.chain(std::iter::once(RawValue::Binary(TEXT)));
    candidates
        .find_map(|value| E::decode_tolerant(&value).ok())
        .map(|value| value.into_value())
        .unwrap_or_else(|| panic!("no canary for {}", std::any::type_name::<E>()))
}
