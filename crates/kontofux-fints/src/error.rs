//! The error type of the engine and the drivers (docs/API.md §4).
//!
//! Every failure has a typed variant with its source; none is reduced to a
//! string. The enum is `#[non_exhaustive]`, because a protocol library gains
//! failure modes over time and each should not cost a major version. Callers
//! branch on the stable classification methods instead:
//! [`Error::remedy`] (what to do), [`Error::order_fate`] (what became of an
//! order), [`Error::dialog`] (what became of the dialog),
//! [`Error::feedback`] (every return code of the bank).

mod fate;
mod not_offered;
mod protocol;
mod refusal;

use std::fmt;

pub use self::fate::{DialogFate, Remedy};
pub use self::not_offered::NotOffered;
pub use self::protocol::{ProtocolError, SetupRequired};
pub use self::refusal::{DialogGone, Refusal, TanProblem, TanRefusal};
pub use crate::outcome::{DoubtReason, InDoubt, Unsettled};

// The payloads of `Error` that the protocol tier defines (docs/API.md
// §2.2): stable here whether or not `unstable-protocol` makes their home
// modules public.
#[doc(inline)]
pub use crate::rah::{CryptoError, MediumError};
#[doc(inline)]
pub use crate::security::SecurityError;
#[doc(inline)]
pub use crate::v3::message::MessageError;
#[doc(inline)]
pub use crate::v3::segment::EncodeError;
#[doc(inline)]
pub use crate::v3::segment::SegmentError;
#[doc(inline)]
pub use crate::v3::segment::element::ElementError;
#[doc(inline)]
pub use crate::v3::wire::WireError;

use crate::feedback::Rejection;
use crate::limits::LimitExceeded;
use crate::state::{SetupError, StateError};
use crate::store;
use crate::transport;

/// Why an engine or driver call failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The bank refused the PIN (9340, 9942 at any scope, 9910, or an error
    /// for the signature; with a key, the signature) [Codes B.4]. Nothing
    /// was executed. **Never retried** by the library: do not reuse this
    /// PIN, every attempt counts towards the bank's lock. Show the bank's
    /// text ([`Refusal::feedback`]): 9910 also means "Chipkarte gesperrt" or
    /// "TAN-Reihe gesperrt" [Codes B.4], where other PINs cannot help.
    WrongPin(Refusal),
    /// The bank has locked the PIN or the access: 9930, 9931, or 3938
    /// "Zugang vorläufig gesperrt", which ends the login although it is a
    /// warning [Codes B.3, B.4]. Nothing more is sent with this PIN.
    AccessLocked(Refusal),
    /// The bank changed the user's login data (3072 "Neue Anmeldedaten"):
    /// the dialog was ended, and from now on only the new ids work
    /// ([`Refusal::new_user_id`], [`Refusal::new_customer_id`])
    /// [Codes C.6].
    NewLoginData(Refusal),
    /// The bank refused the TAN of a challenge ([`TanRefusal::problem`]).
    /// The order was not executed.
    WrongTan(TanRefusal),
    /// The bank declined the order: it was **not** executed. All its return
    /// codes are inside. The dialog is still open, unless the bank refused
    /// the message with the order as a whole ([`Rejection::dialog_ended`]).
    Rejected(Rejection),
    /// **The order may or may not have been executed**: the answer was lost
    /// or cannot be read, or its codes leave the outcome open
    /// ([`InDoubt::reason`]). Do not send the order again; let the user
    /// check the account. The drivers list it in `Access::orders_in_doubt`
    /// ([`InDoubt::intent`]) until it is resolved.
    InDoubt(InDoubt),
    /// The transport failed for a request that carried no order whose
    /// delivery matters, or nothing was sent. With
    /// [`Delivery::NotSent`](transport::Delivery::NotSent) the dialog is as
    /// usable as before and the same call can be made again.
    Transport(transport::Error),
    /// The bank's answer cannot be read or breaks the rules of the dialog,
    /// for a request without an order.
    Protocol(ProtocolError),
    /// A bound was hit.
    Limit(LimitExceeded),
    /// The security envelope could not be built or checked.
    Security(SecurityError),
    /// The request cannot be made: not offered by the bank, not permitted for
    /// the account, not allowed by the bank's parameters, or in a protocol
    /// version this library does not speak. Nothing was sent.
    NotOffered(NotOffered),
    /// Strict serialisation refused the request. Nothing was sent.
    Invalid(EncodeError),
    /// A decision or a step is missing before this call can work. Nothing was
    /// sent.
    Setup(SetupRequired),
    /// A choice could not be recorded in the state.
    Choice(SetupError),
    /// The record of the access is full of orders the application has not
    /// settled ([`Unsettled`]): acknowledge accepted orders and resolve
    /// orders in doubt, then submit again. **Nothing was sent.**
    OrdersUnsettled(Unsettled),
    /// The store of the driver failed where the request depends on it:
    /// loading the record, or writing the intent before a request that may
    /// execute an order. **Nothing was sent**; the dialog is as usable as
    /// before. (A store failure *after* an answer arrived is not an error:
    /// see [`crate::store`].)
    Store(store::Error),
    /// The application cancelled a challenge; nothing was sent. The order
    /// of a TAN or payee challenge was not authorised and therefore not
    /// executed. (A cancelled decoupled approval of an order is not this
    /// error but [`Error::InDoubt`] with [`DoubtReason::ChallengeDropped`]:
    /// it may have been given on the other device all the same.)
    Cancelled,
    /// The bank refused the answer to a challenge before it authorised
    /// anything: it no longer knows the dialog. The answer may be given
    /// again safely; the drivers do that in a new dialog where the bank
    /// allows it. (A PIN change or a lock is [`Error::InDoubt`] instead where
    /// the bank says nothing but that it ended the dialog.)
    DialogGone(DialogGone),
    /// The call needs the dialog of the access in another state: a dialog is
    /// open where the call opens its own, a challenge is not answered yet,
    /// or there is no open dialog to execute in (`Access::open` first).
    /// Nothing was sent.
    Busy,
    /// A continuation, a state or a stored record was given to an access for
    /// another bank, user or customer than the one it belongs to. Nothing
    /// was sent.
    WrongAccess,
    /// Persisted bytes could not be loaded.
    State(StateError),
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
            Self::Transport(_) => f.write_str("the bank could not be reached"),
            Self::Protocol(error) => error.fmt(f),
            Self::Limit(limit) => limit.fmt(f),
            Self::Security(_) => f.write_str("message security failed"),
            Self::NotOffered(not_offered) => not_offered.fmt(f),
            Self::Invalid(_) => f.write_str("the request cannot be expressed in the protocol"),
            Self::Setup(required) => required.fmt(f),
            Self::Choice(error) => error.fmt(f),
            Self::OrdersUnsettled(unsettled) => unsettled.fmt(f),
            Self::Store(_) => f.write_str("the store failed; nothing was sent"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::DialogGone(gone) => gone.fmt(f),
            Self::Busy => f.write_str("another call holds the dialog of the access"),
            Self::WrongAccess => f.write_str("the continuation or stored data belongs to another access"),
            Self::State(_) => f.write_str("persisted data could not be loaded"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InDoubt(doubt) => std::error::Error::source(doubt),
            Self::Transport(error) => Some(error),
            Self::Protocol(error) => std::error::Error::source(error),
            Self::Security(error) => Some(error),
            Self::Invalid(error) => Some(error),
            Self::State(error) => Some(error),
            Self::Store(error) => Some(error),
            _ => None,
        }
    }
}

macro_rules! from {
    ($($source:ty => $variant:ident),* $(,)?) => {
        $(
            impl From<$source> for Error {
                fn from(source: $source) -> Self {
                    Self::$variant(source)
                }
            }
        )*
    };
}

impl From<WireError> for Error {
    /// An answer that is not a FinTS message, to a request without an order.
    fn from(error: WireError) -> Self {
        Self::Protocol(ProtocolError::Unreadable(MessageError::Wire(error)))
    }
}

from! {
    ProtocolError => Protocol,
    Rejection => Rejected,
    InDoubt => InDoubt,
    SecurityError => Security,
    NotOffered => NotOffered,
    EncodeError => Invalid,
    SetupRequired => Setup,
    SetupError => Choice,
    StateError => State,
    LimitExceeded => Limit,
}

#[cfg(test)]
mod tests;
