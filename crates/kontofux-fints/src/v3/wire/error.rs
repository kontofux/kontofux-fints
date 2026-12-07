//! The errors of the wire layer.

use std::fmt;

use crate::compat::Deviation;
use crate::limits::LimitExceeded;

/// Why bytes could not be read or written as a FinTS message.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WireError {
    /// A bound of [`Limits`](crate::limits::Limits) was hit. Nothing beyond it was allocated.
    Limit(LimitExceeded),
    /// The input violates the syntax in a way no enumerated deviation covers.
    Syntax {
        /// The byte offset at which parsing stopped.
        offset: usize,
    },
    /// A deviation that the conformance mode in effect does not accept.
    Deviation(Deviation),
    /// The writer was used out of order, for example a value outside a segment.
    Misuse,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(limit) => limit.fmt(f),
            Self::Syntax { offset } => write!(f, "syntax error at byte {offset}"),
            Self::Deviation(deviation) => write!(f, "deviation from the standard: {deviation}"),
            Self::Misuse => f.write_str("the writer was used out of order"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<LimitExceeded> for WireError {
    fn from(limit: LimitExceeded) -> Self {
        Self::Limit(limit)
    }
}
