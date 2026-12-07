//! A bank answer that breaks the rules of the dialog, and what is missing
//! before a call can work.

use std::fmt;

use crate::feedback::FeedbackSet;
use crate::types::SegmentId;
use crate::v3::message::MessageError;

/// A violation of the dialog rules by the bank's answer, or an answer that
/// cannot be read. For a request that could execute an order the engine
/// reports these as [`crate::Error::InDoubt`] instead, with this error as
/// the cause.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProtocolError {
    /// The answer is not a FinTS message, even read tolerantly, or a segment
    /// of it cannot be decoded.
    Unreadable(MessageError),
    /// The answer to a PIN-signed initialisation (a login, a
    /// synchronisation) cannot be read, so its return codes were never
    /// seen: it may have refused the PIN. Its remedy is
    /// [`Remedy::RetryWithUser`](super::Remedy::RetryWithUser): never try
    /// again on the application's own.
    UnreadInitialisation(MessageError),
    /// The answer belongs to another dialog.
    DialogMismatch,
    /// The answer has another message number than the request.
    MessageNumber {
        /// The number of the request.
        expected: u16,
        /// The number in the answer.
        found: u16,
    },
    /// A segment that the answer must contain is missing.
    MissingSegment(SegmentId),
    /// The answer repeats a segment whose content can be taken only once
    /// here, for example pending camt documents in two `HICAZ` for a request
    /// about one account [Messages C.2.3.1.1.1].
    RepeatedSegment(SegmentId),
    /// The bank continued a paged answer (3040) with the touchdown point
    /// it was just asked with [Formals B.6.3]: the next request would get
    /// the same page again.
    RepeatedTouchdown,
    /// The bank ended the dialog (return code 9800 or a refused
    /// initialisation). The return codes say why.
    Aborted(FeedbackSet),
    /// The return codes leave open whether the bank answered the request
    /// (9000, or 9050 without a code for the request's segments)
    /// [Formals B.7.5.2]. The request carried no order.
    Undecided(FeedbackSet),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(_) => f.write_str("the bank's answer is not a valid message"),
            Self::UnreadInitialisation(_) => {
                f.write_str("the bank's answer to the login is not a valid message; it may have refused the PIN")
            }
            Self::DialogMismatch => f.write_str("the answer belongs to another dialog"),
            Self::MessageNumber { expected, found } => {
                write!(f, "the answer has message number {found}, expected {expected}")
            }
            Self::MissingSegment(segment) => write!(f, "the answer lacks the segment {segment}"),
            Self::RepeatedSegment(segment) => write!(f, "the answer repeats the segment {segment}"),
            Self::RepeatedTouchdown => f.write_str("the bank repeated the touchdown point of the last page"),
            Self::Aborted(_) => f.write_str("the bank ended the dialog"),
            Self::Undecided(_) => f.write_str("the bank's answer does not say whether it processed the request"),
        }
    }
}

impl std::error::Error for ProtocolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable(error) | Self::UnreadInitialisation(error) => Some(error),
            _ => None,
        }
    }
}

/// What the application must do before the call can work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetupRequired {
    /// Synchronise first: no system id or parameter data is known.
    Synchronization,
    /// Choose a TAN method ([`crate::state::AccessState::select_tan_method`]).
    TanMethod,
    /// Choose a TAN medium ([`crate::state::AccessState::select_tan_medium`])
    /// from the list that `Access::list_tan_media` returns.
    TanMedium,
}

impl fmt::Display for SetupRequired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Synchronization => f.write_str("the access must be synchronised first"),
            Self::TanMethod => f.write_str("a TAN method must be chosen first"),
            Self::TanMedium => f.write_str("a TAN medium must be chosen first"),
        }
    }
}
