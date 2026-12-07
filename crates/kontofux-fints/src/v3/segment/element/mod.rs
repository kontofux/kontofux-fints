//! Data element formats (Formals B.4): one Rust type per format, each with
//! its length and character rules.
//!
//! | Format | Type | Rule |
//! |---|---|---|
//! | `an ..N` | [`An<N>`](An), `UserId` and the other `id` types of [`crate::types`] | ISO 8859-1 without CR and LF; `id` is `an ..30` |
//! | `an ..N`, secret | [`SecretAn<N>`](SecretAn) (an activation code; PIN and TAN have types of their own) | as `an`, erased on drop, never printed |
//! | `txt ..N` | [`Txt<N>`](Txt) | ISO 8859-1 including CR and LF |
//! | `num ..N` | [`Num<N>`](Num) | digits, no leading zero |
//! | `dig ..N` | [`Dig<N>`](Dig) | digits, leading zeros kept |
//! | `wrt` (`float ..15`) | [`Decimal`](crate::types::Decimal) | digits, mandatory comma, no trailing fraction zeros, no leading zero but before the comma |
//! | `bin ..N` | [`Bin<N>`](Bin) | `@len@` and raw bytes, never interpreted |
//! | `jn` | `bool` | `J` or `N` |
//! | `dat` / `vdat` | [`Date`](crate::types::Date) / [`VirtualDate`] | `JJJJMMTT`; `vdat` allows day 31 in every month |
//! | `tim` | [`Time`](crate::types::Time) | `hhmmss` |
//! | `ctr` | [`Country`] | ISO 3166-1 numeric, 3 digits |
//! | `cur` | [`Currency`](crate::types::Currency) | ISO 4217, 3 upper-case letters |
//! | `code` | an enum per code list | only the listed values |
//!
//! Lengths count characters before escaping (Formals B.3.3). Values are
//! written exactly as constructed: the writer never trims, pads or replaces
//! (strict out, docs/ARCHITECTURE.md §4); the constructors refuse what the
//! format cannot hold.
//!
//! Construction of the value types validates like the identifiers of
//! [`crate::types`]: `new` is the only fallible step. Reading goes through
//! [`Element::decode`] (strict) or `Element::decode_tolerant`, which
//! accepts the enumerated deviations of a format and names them
//! (docs/ARCHITECTURE.md §14.1): an `an`/`txt`/`id` value that is too long
//! ([`DeviationKind::LengthExceeded`]) or that arrives in UTF-8 instead of
//! ISO 8859-1 ([`DeviationKind::Utf8InText`]) is kept. The segment codec
//! reports them through its conformance mode.

mod binary;
mod calendar;
mod codes;
mod identifiers;
mod number;
mod secret;
mod text;

use std::fmt;

use crate::compat::DeviationKind;
use crate::types::{InvalidReason, InvalidValue};
use crate::v3::wire::RawValue;

pub use self::binary::{Bin, Bytes};
pub use self::number::{Country, Dig, Num};
pub(crate) use self::number::{fixed_digits, numeric};
pub use self::secret::SecretAn;
pub use self::text::{An, Token, Txt};
pub use crate::types::VirtualDate;

/// The format column of a specification table (Formals B.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Format {
    /// `an`: alphanumeric.
    Alphanumeric,
    /// `txt`: text, line breaks allowed.
    Text,
    /// `num`: numeric, no leading zeros.
    Numeric,
    /// `dig`: digits, leading zeros allowed.
    Digits,
    /// `float` / `wrt`: decimal with comma.
    Float,
    /// `bin`: binary.
    Binary,
    /// `jn`: yes or no.
    YesNo,
    /// `code`: one of the listed values.
    Code,
    /// `dat`: date.
    Date,
    /// `vdat`: virtual date.
    VirtualDate,
    /// `tim`: time.
    Time,
    /// `id`: identification, `an ..30`.
    Id,
    /// `ctr`: country code.
    Country,
    /// `cur`: currency code.
    Currency,
}

/// Why a single value could not be read or written in its format.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ElementError {
    /// The value is empty where the format needs content.
    Empty,
    /// The value is longer than its definition allows.
    TooLong {
        /// The maximum length in characters (bytes for `bin`).
        max: usize,
    },
    /// The value has a fixed length and does not meet it.
    WrongLength {
        /// The required length.
        expected: usize,
    },
    /// A character the format does not allow, such as a letter in `num` or a
    /// line break in `an`, or a value whose structure the format does not
    /// allow (a `float` without its comma).
    InvalidCharacter,
    /// A leading zero where the format forbids it (`num`, `float`).
    LeadingZero,
    /// A well-formed value that cannot exist: 30 February, hour 24, a
    /// negative `wrt`, a number above the range of its type.
    OutOfRange,
    /// A code that is not in the list of the element.
    UnknownCode,
    /// Writing: the character is outside ISO 8859-1.
    Unrepresentable {
        /// The character.
        character: char,
    },
    /// Reading: binary data where the format is not `bin`.
    UnexpectedBinary,
    /// Reading: text where the format is `bin`.
    ExpectedBinary,
    /// Reading: text in UTF-8 instead of ISO 8859-1 (strict reading only;
    /// `Element::decode_tolerant` accepts it as
    /// [`DeviationKind::Utf8InText`]).
    Utf8,
}

impl fmt::Display for ElementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the value is empty"),
            Self::TooLong { max } => write!(f, "the value is longer than {max}"),
            Self::WrongLength { expected } => write!(f, "the value must have length {expected}"),
            Self::InvalidCharacter => f.write_str("the value contains a character its format does not allow"),
            Self::LeadingZero => f.write_str("the number has a leading zero"),
            Self::OutOfRange => f.write_str("the value is out of range"),
            Self::UnknownCode => f.write_str("the code is not defined for this element"),
            Self::Unrepresentable { character } => write!(f, "{character:?} is not in ISO 8859-1"),
            Self::UnexpectedBinary => f.write_str("binary data where text was expected"),
            Self::ExpectedBinary => f.write_str("text where binary data was expected"),
            Self::Utf8 => f.write_str("the text is UTF-8, not ISO 8859-1"),
        }
    }
}

impl std::error::Error for ElementError {}

impl From<InvalidValue> for ElementError {
    /// The constructor rule a value broke, as the format error.
    fn from(invalid: InvalidValue) -> Self {
        match invalid.reason() {
            InvalidReason::Empty => Self::Empty,
            InvalidReason::TooLong { max } => Self::TooLong { max },
            InvalidReason::OutOfRange => Self::OutOfRange,
            // Wrong length, characters, arrangement or check digits: the
            // value is not one of the format's.
            _ => Self::InvalidCharacter,
        }
    }
}

/// A value read tolerantly, with the enumerated deviations it needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tolerated<T> {
    value: T,
    /// Empty, and then without allocation, for a value that conforms.
    deviations: Vec<DeviationKind>,
}

impl<T> Tolerated<T> {
    /// A value that conforms to its format.
    pub fn clean(value: T) -> Self {
        Self { value, deviations: Vec::new() }
    }

    /// Adds a deviation the value needed.
    #[must_use]
    pub fn with(mut self, kind: DeviationKind) -> Self {
        self.deviations.push(kind);
        self
    }

    /// The deviations, in the order they were found.
    pub fn deviations(&self) -> impl Iterator<Item = DeviationKind> + '_ {
        self.deviations.iter().copied()
    }

    /// Whether the value conforms to its format.
    pub fn is_clean(&self) -> bool {
        self.deviations.is_empty()
    }

    /// The value.
    pub fn into_value(self) -> T {
        self.value
    }

    /// Converts the value, keeping the deviations.
    pub fn map<U>(self, convert: impl FnOnce(T) -> U) -> Tolerated<U> {
        Tolerated { value: convert(self.value), deviations: self.deviations }
    }
}

/// One data element in its format: the unit the field walk of a segment
/// reads and writes.
///
/// A present value is never empty: an empty element is an absent one
/// (Formals H.1.5), which the segment codec maps to `None` or to
/// [`SegmentError::Missing`](super::SegmentError::Missing).
pub trait Element: Sized {
    /// The format of the specification.
    const FORMAT: Format;

    /// Reads a value strictly by the rules of its format.
    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError>;

    /// Reads a value, accepting the deviations of [`DeviationKind`] the
    /// format tolerates and naming them. The default is strict reading.
    fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
        Self::decode(value).map(Tolerated::clean)
    }

    /// The canonical wire form of the value, escapes not yet applied.
    fn encode(&self) -> Result<RawValue<'_>, ElementError>;
}

/// The bytes of a text value; binary data is refused.
pub(crate) fn text_bytes<'v>(value: &'v RawValue<'_>) -> Result<&'v [u8], ElementError> {
    match value {
        RawValue::Text(bytes) if bytes.is_empty() => Err(ElementError::Empty),
        RawValue::Text(bytes) => Ok(bytes),
        RawValue::Binary(_) => Err(ElementError::UnexpectedBinary),
    }
}

/// A text value of ASCII characters, for the formats whose characters are
/// all ASCII (numbers, dates, codes).
pub(crate) fn ascii<'v>(value: &'v RawValue<'_>) -> Result<&'v str, ElementError> {
    let bytes = text_bytes(value)?;
    if !bytes.is_ascii() {
        return Err(ElementError::InvalidCharacter);
    }
    std::str::from_utf8(bytes).map_err(|_| ElementError::InvalidCharacter)
}

/// An owned text value from a string of ASCII or ISO 8859-1 characters.
pub(crate) fn owned_text(text: &str) -> Result<RawValue<'static>, ElementError> {
    crate::text::to_latin1(text)
        .map(|bytes| RawValue::Text(bytes.into()))
        .map_err(|error| ElementError::Unrepresentable { character: error.character() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tolerated_value_keeps_its_deviations_in_order() {
        let value = Tolerated::clean(1).with(DeviationKind::Utf8InText).with(DeviationKind::LengthExceeded);
        assert_eq!(value.deviations().collect::<Vec<_>>(), [DeviationKind::Utf8InText, DeviationKind::LengthExceeded]);
        assert!(!value.is_clean());
        assert_eq!(value.map(|n| n + 1).into_value(), 2);
    }

    #[test]
    fn constructor_reasons_map_to_format_errors() {
        let invalid = InvalidValue::new("x", InvalidReason::TooLong { max: 3 });
        assert_eq!(ElementError::from(invalid), ElementError::TooLong { max: 3 });
        let invalid = InvalidValue::new("x", InvalidReason::Checksum);
        assert_eq!(ElementError::from(invalid), ElementError::InvalidCharacter);
    }
}
