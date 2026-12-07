//! The errors of the segment layer.

use std::fmt;

use super::element::ElementError;
use crate::compat::Deviation;
use crate::types::ElementRef;
use crate::v3::wire::WireError;

/// Why a raw segment could not be decoded into its type.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SegmentError {
    /// The raw segment has another identifier or version than the type.
    WrongSegment,
    /// A mandatory element is missing.
    Missing {
        /// The name of the field in the Rust type; for a field inside a
        /// group, that of the segment field that holds the group.
        field: &'static str,
        /// The position where the field starts, where known.
        at: Option<ElementRef>,
    },
    /// An element does not have the format its definition requires, or a
    /// rule of the specification that makes the data unusable is broken.
    Malformed {
        /// The name of the field in the Rust type; for a field inside a
        /// group, that of the segment field that holds the group.
        field: &'static str,
        /// The position of the element, where known.
        at: Option<ElementRef>,
        /// Why the element could not be read, for an element outside its
        /// format.
        cause: Option<ElementError>,
    },
    /// Data elements beyond the last field of the segment's definition,
    /// starting at the one-based position `element`.
    Excess {
        /// The first data element without a definition.
        element: u16,
    },
    /// A deviation that the conformance mode in effect does not accept.
    Deviation(Deviation),
    /// The bytes are not one well-formed segment (only from
    /// `codec::from_bytes`).
    Wire(WireError),
}

impl SegmentError {
    /// `field` is missing; where is not known.
    pub fn missing(field: &'static str) -> Self {
        Self::Missing { field, at: None }
    }

    /// `field` is malformed; where and why are not known.
    pub fn malformed(field: &'static str) -> Self {
        Self::Malformed { field, at: None, cause: None }
    }
}

/// ` at 3,2` for a known position, nothing otherwise.
struct Position(Option<ElementRef>);

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(ElementRef { element, group_element: Some(group_element) }) => {
                write!(f, " at {element},{group_element}")
            }
            Some(ElementRef { element, group_element: None }) => write!(f, " at {element}"),
            None => Ok(()),
        }
    }
}

impl fmt::Display for SegmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongSegment => f.write_str("the segment has another identifier or version"),
            Self::Missing { field, at } => write!(f, "mandatory element `{field}`{} is missing", Position(*at)),
            Self::Malformed { field, at, cause: None } => write!(f, "element `{field}`{} is malformed", Position(*at)),
            Self::Malformed { field, at, cause: Some(cause) } => {
                write!(f, "element `{field}`{} is malformed: {cause}", Position(*at))
            }
            Self::Excess { element } => write!(f, "data element {element} and those after it are not defined"),
            Self::Deviation(deviation) => write!(f, "deviation from the standard: {deviation}"),
            Self::Wire(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SegmentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Wire(error) => Some(error),
            Self::Malformed { cause: Some(cause), .. } => Some(cause),
            _ => None,
        }
    }
}

impl From<WireError> for SegmentError {
    /// A deviation the wire layer refused stays a deviation.
    fn from(error: WireError) -> Self {
        match error {
            WireError::Deviation(deviation) => Self::Deviation(deviation),
            error => Self::Wire(error),
        }
    }
}

/// Why a value could not be written strictly.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EncodeError {
    /// A character is outside the dialog's character set.
    Unrepresentable {
        /// The name of the field in the Rust type.
        field: &'static str,
        /// The character.
        character: char,
    },
    /// A secret (PIN, TAN) contains a character outside the dialog's
    /// character set. Which character is not said: it is part of the
    /// secret.
    UnrepresentableSecret {
        /// The name of the field in the Rust type.
        field: &'static str,
    },
    /// A value is longer than its definition allows.
    TooLong {
        /// The name of the field in the Rust type.
        field: &'static str,
        /// The maximum length in bytes.
        max: usize,
    },
    /// A field that is mandatory under the given conditions is empty.
    Missing {
        /// The name of the field in the Rust type.
        field: &'static str,
    },
    /// A field is set although the specification forbids it under the given
    /// conditions (status `N` of a conditional element, Formals B.3.1).
    NotAllowed {
        /// The name of the field in the Rust type.
        field: &'static str,
    },
    /// A value is outside what its format can express, for example a negative
    /// `wrt` or a code value another segment version does not have.
    Invalid {
        /// The name of the field in the Rust type.
        field: &'static str,
    },
    /// A value contradicts the data it describes, for example a stated
    /// batch total that differs from the sum of the document's amounts.
    Inconsistent {
        /// The name of the field in the Rust type.
        field: &'static str,
    },
    /// The wire writer refused.
    Wire(WireError),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unrepresentable { field, character } => {
                write!(f, "`{field}` contains {character:?}, which the bank's character set lacks")
            }
            Self::UnrepresentableSecret { field } => {
                write!(f, "`{field}` contains a character the bank's character set lacks")
            }
            Self::TooLong { field, max } => write!(f, "`{field}` is longer than {max} bytes"),
            Self::Missing { field } => write!(f, "mandatory field `{field}` is empty"),
            Self::NotAllowed { field } => write!(f, "field `{field}` must be empty here"),
            Self::Inconsistent { field } => write!(f, "`{field}` contradicts the data it describes"),
            Self::Invalid { field } => write!(f, "field `{field}` has a value its format cannot express"),
            Self::Wire(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for EncodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Wire(error) => Some(error),
            _ => None,
        }
    }
}

impl From<WireError> for EncodeError {
    fn from(error: WireError) -> Self {
        Self::Wire(error)
    }
}
