//! What writers report: why a document could not be written.

use std::fmt;

/// Why a document could not be written. Nothing was produced.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WriteError {
    /// The writer does not produce the requested schema.
    UnsupportedSchema(String),
    /// A text contains a character the format does not allow. The writer
    /// never replaces characters: see [`crate::charset`].
    InvalidCharacter {
        /// The field, by its XML element name.
        field: &'static str,
        /// The character and its position.
        character: crate::charset::InvalidCharacter,
    },
    /// A text is longer than the format allows, or empty where it must not
    /// be.
    Length {
        /// The field, by its XML element name.
        field: &'static str,
        /// The most characters allowed.
        max: usize,
    },
    /// A code is not of the form its field requires: purpose and category
    /// purpose codes are four upper-case letters or digits.
    Code {
        /// The field, by its XML element name.
        field: &'static str,
    },
    /// An amount is zero, negative, has more decimal places than the
    /// currency or exceeds the maximum of the scheme, or the sum of the
    /// document's amounts exceeds what its control sum can carry.
    Amount,
    /// The document would contain no payment.
    Empty,
    /// The creation time ([`crate::pain001::Created`]) is not a time of
    /// day.
    InvalidTime,
    /// An element the rules require for this document has no value: the
    /// postal address of a debtor outside the EU/EEA, or the details of an
    /// amended mandate ([`crate::pain008`]).
    Missing {
        /// The field, by its XML element name.
        field: &'static str,
    },
    /// An element the rules forbid in this document: in an MT 502, the
    /// depot key of a purchase (`:70C::SKDE`, "nur bei Verkäufen"
    /// [Datenformate C.1.2]).
    NotAllowed {
        /// The field, by its tag and qualifier.
        field: &'static str,
    },
    /// A value differs from the one it must equal: the depot of an MT 502
    /// and the depot of the segment that carries it
    /// (`bridge`, feature `kontofux-fints`; [Messages C.4.1.2.3] "Depot": "Das Feld muss
    /// identisch sein mit dem Depotkonto im Feld B2:97A:").
    Mismatch {
        /// The field, by its tag and qualifier.
        field: &'static str,
    },
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchema(name) => write!(f, "cannot write schema {name}"),
            Self::InvalidCharacter { field, character } => write!(f, "{field}: {character}"),
            Self::Length { field, max } => write!(f, "{field} must have 1 to {max} characters"),
            Self::Code { field } => write!(f, "{field} is not a valid code"),
            Self::Amount => f.write_str("the amount cannot be transferred"),
            Self::Empty => f.write_str("the document would contain no payment"),
            Self::InvalidTime => f.write_str("the creation time is not a time of day"),
            Self::Missing { field } => write!(f, "{field} is required here"),
            Self::NotAllowed { field } => write!(f, "{field} is not allowed here"),
            Self::Mismatch { field } => write!(f, "{field} differs from the value it must equal"),
        }
    }
}

impl std::error::Error for WriteError {}
