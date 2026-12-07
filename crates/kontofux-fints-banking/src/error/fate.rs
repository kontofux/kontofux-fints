//! The classification of an [`Error`], as the protocol library classifies
//! its own: the cases taken over from it keep its answers (a unit test
//! compares them case by case), the facade's own cases send nothing.

use kontofux_fints::error::{DialogFate, ProtocolError, Remedy, SetupRequired};
use kontofux_fints::feedback::FeedbackSet;
use kontofux_fints::limits::LimitKind;
use kontofux_fints::outcome::OrderFate;
use kontofux_fints::transport::{Delivery, Kind};

use super::Error;

impl Error {
    /// What the error did to the dialog. [`DialogFate::Alive`]: nothing was
    /// sent, or the bank declined an order or a TAN and kept the dialog
    /// open; the next call can go ahead.
    pub fn dialog(&self) -> DialogFate {
        match self {
            Self::Rejected(rejection) if !rejection.dialog_ended() => DialogFate::Alive,
            Self::WrongTan(refusal) if !refusal.dialog_ended() => DialogFate::Alive,
            Self::Limit(limit) if matches!(limit.kind(), LimitKind::Pages | LimitKind::Polls) => DialogFate::Alive,
            Self::Transport(error) if error.delivery() == Delivery::NotSent => DialogFate::Alive,
            Self::Transport(_) => DialogFate::Unknown,
            Self::InDoubt(doubt) => doubt.dialog(),
            Self::Rejected(_)
            | Self::WrongTan(_)
            | Self::WrongPin(_)
            | Self::AccessLocked(_)
            | Self::NewLoginData(_)
            | Self::Protocol(_)
            | Self::DialogGone(_)
            | Self::Limit(_) => DialogFate::Closed,
            Self::Other(other) => other.dialog(),
            _ => DialogFate::Alive,
        }
    }

    /// What the error says about an order: [`OrderFate::InDoubt`] for
    /// [`Error::InDoubt`], [`OrderFate::Executed`] for [`Error::PinChanged`]
    /// (store the new PIN). Every other error means that the order of the
    /// call was not executed.
    ///
    /// Check it before [`Error::remedy`]: an order in doubt whose answer
    /// also refused the PIN has the remedy of that refusal (ask for the
    /// PIN), and only `order_fate` says the order is in doubt.
    pub fn order_fate(&self) -> OrderFate {
        match self {
            Self::InDoubt(_) => OrderFate::InDoubt,
            Self::PinChanged(_) => OrderFate::Executed,
            _ => OrderFate::NotExecuted,
        }
    }

    /// What the application should do about the error, after
    /// [`Error::order_fate`]. An order in doubt whose answer also refused
    /// the PIN has the remedy of that refusal
    /// ([`InDoubt::credentials_refusal`](kontofux_fints::outcome::InDoubt::credentials_refusal));
    /// only [`Error::order_fate`] says it is in doubt all the same, so check
    /// that first: ask for the PIN *and* let the user settle the order.
    pub fn remedy(&self) -> Remedy {
        let refusal = matches!(self, Self::Protocol(_) | Self::Rejected(_) | Self::DialogGone(_));
        let aborted = matches!(self, Self::Protocol(ProtocolError::Aborted(_)));
        if let Some(remedy) = self.feedback().filter(|_| refusal).and_then(|f| Remedy::of_refusal(f, aborted)) {
            return remedy;
        }
        match self {
            Self::WrongPin(_) => Remedy::AskForPin,
            Self::Protocol(ProtocolError::UnreadInitialisation(_)) => Remedy::RetryWithUser,
            Self::AccessLocked(_) | Self::NotOffered(_) => Remedy::ContactBank,
            Self::Other(other) => other.remedy(),
            Self::NewLoginData(_) | Self::PinChanged(_) => Remedy::UpdateLoginData,
            Self::WrongTan(_) => Remedy::AskForTan,
            Self::Rejected(_) => Remedy::CheckAccount,
            Self::InDoubt(doubt) => doubt.credentials_refusal().map_or(Remedy::Settle, kontofux_fints::Error::remedy),
            Self::OrdersUnsettled(_) => Remedy::Settle,
            Self::Setup(SetupRequired::Synchronization) | Self::State(_) => Remedy::Resynchronize,
            Self::Setup(_) | Self::Choice(_) => Remedy::ChooseTanMethod,
            Self::Field(_) | Self::DateOutOfRange { .. } | Self::Document(_) | Self::NotLoggedIn | Self::Stale => {
                Remedy::FixRequest
            }
            _ => Remedy::RetryLater,
        }
    }

    /// The bank's return codes, for every error that comes from an answer.
    pub fn feedback(&self) -> Option<&FeedbackSet> {
        match self {
            Self::Rejected(rejection) => Some(rejection.feedback()),
            Self::WrongPin(refusal) | Self::AccessLocked(refusal) | Self::NewLoginData(refusal) => {
                Some(refusal.feedback())
            }
            Self::WrongTan(refusal) => Some(refusal.feedback()),
            Self::InDoubt(doubt) => doubt.feedback(),
            Self::DialogGone(gone) => Some(gone.feedback()),
            Self::Protocol(ProtocolError::Aborted(feedback)) | Self::Protocol(ProtocolError::Undecided(feedback)) => {
                Some(feedback)
            }
            Self::PinChanged(reply) => Some(reply.feedback()),
            _ => None,
        }
    }

    /// Whether the same call can simply be made again: only when nothing was
    /// sent and the cause is transient (a connection or a timeout).
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Transport(error) => {
                error.delivery() == Delivery::NotSent && matches!(error.kind(), Kind::Connect | Kind::Timeout)
            }
            _ => false,
        }
    }
}
