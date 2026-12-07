//! The error type of the testkit.

use std::fmt;

use crate::script::Mismatch;

/// Why a testkit facility could not do what was asked.
///
/// Transports report it as the source of a
/// [`kontofux_fints::transport::Error`], so that the library under test sees
/// an ordinary transport failure and the test can still find out why.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A request was not the one the script or the recording expected.
    Mismatch(Mismatch),
    /// Bytes given to the testkit (a request to the mock bank) are not what
    /// they claim to be.
    Malformed {
        /// What was being read.
        what: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mismatch(mismatch) => write!(f, "{mismatch}"),
            Self::Malformed { what } => write!(f, "malformed {what}"),
        }
    }
}

impl std::error::Error for Error {}
