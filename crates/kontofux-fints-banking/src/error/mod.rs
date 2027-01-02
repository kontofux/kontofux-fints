//! The one error type of the facade (docs/API.md §4.4).
//!
//! Flat: the protocol library's error cases keep their payload types
//! (re-exported at the crate root), and the facade adds its own. Nothing is
//! wrapped in a second error type, so an application matches one enum.
//! [`Error::order_fate`], [`Error::dialog`], [`Error::remedy`] and
//! [`Error::feedback`] classify it as the protocol library does.

mod fate;
mod field;
pub(crate) mod incomplete;
#[cfg(test)]
mod tests;

use std::fmt;

use kontofux_fints::error::{
    DialogFate, DialogGone, NotOffered, ProtocolError, Refusal, Remedy, SetupRequired, TanRefusal,
};
use kontofux_fints::feedback::{Rejection, Reply, ReturnCode};
use kontofux_fints::limits::LimitExceeded;
use kontofux_fints::outcome::{InDoubt, Unsettled};
use kontofux_fints::state::{SetupError, StateError};
use kontofux_fints::types::{Date, SegmentId};
use kontofux_fints_formats::{ReadError, WriteError};

pub use self::field::{Field, FieldError, FieldProblem};
pub use self::incomplete::{Gap, Incomplete};

/// Why a call of the facade failed.
///
/// Every case says whether anything was sent. Match on the cases an
/// application handles itself and classify the rest with [`Error::remedy`];
/// the bank's return codes are always reachable through
/// [`Error::feedback`]. **Only [`Error::InDoubt`] means that an order may
/// have been executed** ([`Error::order_fate`]).
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The bank refused the PIN. Nothing was executed. Never retry with the
    /// same PIN: every attempt counts towards the bank's lock. Show the
    /// bank's text: 9910 also means a locked chip card [Codes B.4].
    WrongPin(Refusal),
    /// The bank has locked the PIN or the access. Nothing more is sent with
    /// this PIN.
    AccessLocked(Refusal),
    /// The bank changed the login data (3072): from now on only the new
    /// ids work ([`Refusal::new_user_id`], [`Refusal::new_customer_id`]).
    NewLoginData(Refusal),
    /// The bank refused the TAN; the order was not executed.
    WrongTan(TanRefusal),
    /// The bank declined the order: it was **not** executed. Every return
    /// code is inside.
    Rejected(Rejection),
    /// **The order may or may not have been executed.** Do not submit it
    /// again: let the user check the account, then
    /// [`resolve`](crate::blocking::Bank::resolve) it.
    InDoubt(InDoubt),
    /// The bank could not be reached, or its answer was lost, for a request
    /// without an order whose delivery matters; or the application cancelled
    /// the call ([`Kind::Cancelled`](kontofux_fints::transport::Kind::Cancelled),
    /// [`BankBuilder::cancel_token`](crate::blocking::BankBuilder::cancel_token)).
    Transport(kontofux_fints::transport::Error),
    /// The bank's answer cannot be read or breaks the rules of the dialog.
    Protocol(ProtocolError),
    /// A bound of the access was hit (pages, polls, sizes).
    Limit(LimitExceeded),
    /// The bank, its parameters or this library do not offer the request,
    /// or the user parameter data do not permit it for the account.
    /// Nothing was sent.
    NotOffered(NotOffered),
    /// The record of orders is full of orders the application has not
    /// settled: acknowledge accepted orders and resolve orders in doubt,
    /// then submit again. Nothing was sent.
    OrdersUnsettled(Unsettled),
    /// The access needs a step first: synchronisation, or the choice of a
    /// TAN method or medium. Nothing was sent.
    Setup(SetupRequired),
    /// A choice (TAN method, TAN medium) is not one the bank offers.
    Choice(SetupError),
    /// Saved state could not be loaded. Nothing was sent.
    State(StateError),
    /// The store failed where the request depends on it. Nothing was sent.
    Store(kontofux_fints::store::Error),
    /// The application cancelled a challenge; nothing was sent, and the
    /// order of the challenge was not executed. (A cancelled decoupled
    /// approval of an order is [`Error::InDoubt`] instead: it may have been
    /// given on the other device all the same.)
    Cancelled,
    /// The bank no longer knows the dialog of a challenge, before it
    /// authorised anything: the order was not executed, and the answer may
    /// be given again. (A PIN change or a lock is [`Error::InDoubt`] instead
    /// where the bank says nothing but that it ended the dialog.)
    DialogGone(DialogGone),
    /// Another call holds the dialog: a challenge is not answered yet (answer
    /// it with `resume`, or drop it), a dialog is open where the call needs
    /// one of its own (`logout` first), or a challenge was given to the
    /// wrong `resume`. Nothing was sent.
    Busy,
    /// The call needs a login: call `login` first. Nothing was sent.
    NotLoggedIn,
    /// A prepared order or fetched documents belong to another state of the
    /// access (new parameter data, another dialog step in between): prepare
    /// or fetch again. Nothing was sent.
    Stale,
    /// A field of an order is not what it must be. Nothing was sent.
    Field(FieldError),
    /// The execution date is outside what the bank accepts: from `earliest`
    /// to `latest` (no upper bound if `None`). Nothing was sent.
    DateOutOfRange {
        /// The first date the bank accepts.
        earliest: Date,
        /// The last date the bank accepts, if it says.
        latest: Option<Date>,
    },
    /// The result is not all the bank holds: an entry could not be read, a
    /// list left entries out, or the bank cut its answer without a way to
    /// continue. What was read is inside ([`Incomplete::partial`]); never
    /// present it as complete. Only for reading calls: the receipt of an
    /// executed order keeps such findings as diagnostics of its reply.
    Incomplete(Incomplete),
    /// A document the bank sent (a statement, a depot statement) cannot be
    /// read.
    Statement(ReadError),
    /// The payment document could not be written: a field does not fit the
    /// format. Nothing was sent.
    Document(WriteError),
    /// **The bank changed the PIN** [PINTAN C.1.1 b)], but the facade no
    /// longer holds the new PIN to hand back. The change stands: the PIN
    /// given to `change_pin` is the user's PIN from now on. Its
    /// [`order_fate`](Error::order_fate) is [`OrderFate::Executed`](kontofux_fints::outcome::OrderFate::Executed)
    /// and its [`remedy`](Error::remedy) [`Remedy::UpdateLoginData`](kontofux_fints::error::Remedy::UpdateLoginData):
    /// store the new PIN.
    PinChanged(Box<Reply<()>>),
    /// Any other failure of the protocol library: a misuse the facade does
    /// not let an application reach, or a security failure. Its
    /// [`source`](std::error::Error::source) is the original error.
    Other(OtherError),
}

/// A failure the facade does not classify further ([`Error::Other`]),
/// with the classification of the protocol library.
#[derive(Debug)]
pub struct OtherError {
    error: Box<dyn std::error::Error + Send + Sync>,
    dialog: DialogFate,
    remedy: Remedy,
}

impl OtherError {
    /// A protocol library error, classified as that library does.
    fn core(error: kontofux_fints::Error) -> Self {
        let (dialog, remedy) = (error.dialog(), error.remedy());
        Self { error: Box::new(error), dialog, remedy }
    }

    /// What the failure did to the dialog.
    pub(crate) fn dialog(&self) -> DialogFate {
        self.dialog
    }

    /// What the application should do.
    pub(crate) fn remedy(&self) -> Remedy {
        self.remedy
    }
}

impl fmt::Display for OtherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for OtherError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.error.as_ref())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongPin(refusal) => write!(f, "the bank refused the PIN: {refusal}"),
            Self::AccessLocked(refusal) => write!(f, "the bank has locked the access: {refusal}"),
            Self::NewLoginData(_) => f.write_str("the bank changed the login data; use the new ones"),
            Self::WrongTan(refusal) => refusal.fmt(f),
            Self::Rejected(rejection) => rejection.fmt(f),
            Self::InDoubt(doubt) => doubt.fmt(f),
            Self::Transport(error) if error.kind() == kontofux_fints::transport::Kind::Cancelled => {
                f.write_str("the call was cancelled")
            }
            Self::Transport(_) => f.write_str("the bank could not be reached"),
            Self::Protocol(error) => error.fmt(f),
            Self::Limit(limit) => limit.fmt(f),
            Self::NotOffered(not_offered) => not_offered.fmt(f),
            Self::OrdersUnsettled(unsettled) => unsettled.fmt(f),
            Self::Setup(required) => required.fmt(f),
            Self::Choice(error) => error.fmt(f),
            Self::State(_) => f.write_str("saved state could not be loaded"),
            Self::Store(_) => f.write_str("the store failed; nothing was sent"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::DialogGone(gone) => gone.fmt(f),
            Self::Busy => f.write_str("another call holds the dialog"),
            Self::NotLoggedIn => f.write_str("no dialog is open: log in first"),
            Self::Stale => f.write_str("prepared for another state of the access: prepare again"),
            Self::Field(error) => error.fmt(f),
            Self::DateOutOfRange { earliest, latest: Some(latest) } => {
                write!(f, "the bank accepts execution dates from {earliest} to {latest}")
            }
            Self::DateOutOfRange { earliest, latest: None } => {
                write!(f, "the bank accepts execution dates from {earliest} on")
            }
            Self::Incomplete(incomplete) => incomplete.fmt(f),
            Self::Statement(error) => error.fmt(f),
            Self::Document(error) => error.fmt(f),
            Self::PinChanged(_) => f.write_str("the bank changed the PIN; use the new one"),
            Self::Other(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InDoubt(doubt) => std::error::Error::source(doubt),
            Self::Transport(error) => Some(error),
            Self::State(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Statement(error) => Some(error),
            Self::Document(error) => Some(error),
            Self::Other(error) => std::error::Error::source(error),
            _ => None,
        }
    }
}

impl Error {
    /// The error of a request that must not need a TAN (`without_tan`) for
    /// `segment`: a refusal because the bank wants one after all (9075
    /// although `HIPINS` exempts the request) is the same
    /// [`NotOffered::AuthenticationRequired`] as one before sending. A
    /// refusal that ended the dialog stays what it is: it says so.
    pub(crate) fn or_needs_tan(self, segment: SegmentId) -> Self {
        match &self {
            Self::Rejected(refused)
                if !refused.dialog_ended() && refused.feedback().contains(ReturnCode::SCA_MISSING) =>
            {
                Self::NotOffered(NotOffered::AuthenticationRequired { segment })
            }
            _ => self,
        }
    }
}

impl From<kontofux_fints::Error> for Error {
    /// Variant to variant; the rest is [`Error::Other`].
    fn from(error: kontofux_fints::Error) -> Self {
        use kontofux_fints::Error as Core;
        match error {
            Core::WrongPin(refusal) => Self::WrongPin(refusal),
            Core::AccessLocked(refusal) => Self::AccessLocked(refusal),
            Core::NewLoginData(refusal) => Self::NewLoginData(refusal),
            Core::WrongTan(refusal) => Self::WrongTan(refusal),
            Core::Rejected(rejection) => Self::Rejected(rejection),
            Core::InDoubt(doubt) => Self::InDoubt(doubt),
            Core::Transport(error) => Self::Transport(error),
            Core::Protocol(error) => Self::Protocol(error),
            Core::Limit(limit) => Self::Limit(limit),
            Core::NotOffered(not_offered) => Self::NotOffered(not_offered),
            Core::OrdersUnsettled(unsettled) => Self::OrdersUnsettled(unsettled),
            Core::Setup(required) => Self::Setup(required),
            Core::Choice(error) => Self::Choice(error),
            Core::State(error) => Self::State(error),
            Core::Store(error) => Self::Store(error),
            Core::Cancelled => Self::Cancelled,
            Core::DialogGone(gone) => Self::DialogGone(gone),
            Core::Busy => Self::Busy,
            other => Self::Other(OtherError::core(other)),
        }
    }
}

impl From<ReadError> for Error {
    fn from(error: ReadError) -> Self {
        Self::Statement(error)
    }
}

impl From<WriteError> for Error {
    fn from(error: WriteError) -> Self {
        Self::Document(error)
    }
}

impl From<FieldError> for Error {
    fn from(error: FieldError) -> Self {
        Self::Field(error)
    }
}

impl From<kontofux_fints::op::CollectError> for Error {
    /// The size bound of a collected document is a bound like the others;
    /// pages that change their format are an answer this library cannot
    /// join.
    fn from(error: kontofux_fints::op::CollectError) -> Self {
        match error {
            kontofux_fints::op::CollectError::Limit(limit) => Self::Limit(limit),
            other => Self::Other(OtherError {
                error: Box::new(other),
                dialog: DialogFate::Alive,
                remedy: Remedy::RetryLater,
            }),
        }
    }
}
