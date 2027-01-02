//! The stable classification of an error: what it did to the dialog, what
//! it says about an order, and what the application should do.

use super::{Error, ProtocolError, SetupRequired};
use crate::compat::Deviation;
use crate::feedback::{FeedbackSet, ReturnCode};
use crate::limits::LimitKind;
use crate::outcome::{DoubtReason, OrderFate};
use crate::security::SecurityError;
use crate::transport::{Delivery, Kind};

/// What an error did to the dialog it occurred in.
///
/// **It says nothing about an order**: a closed dialog can leave an
/// order executed, declined or in doubt. Ask [`Error::order_fate`] for
/// that; only [`Error::InDoubt`] means "may have been executed".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogFate {
    /// The error did not cost the dialog: nothing was sent, or the bank
    /// declined an order or a TAN and kept the dialog open. The access's
    /// dialog is as usable as it was before the call.
    Alive,
    /// The dialog cannot be continued, or was never opened. Where it is
    /// still open at the bank, the drivers end it (`HKEND`) before they
    /// report the error; after a refusal of the credentials, and after a PIN
    /// change, a lock or the lifting of a lock in doubt, nothing more is
    /// sent, and the bank times the dialog out.
    Closed,
    /// A message may have reached the bank without an answer arriving: the
    /// state of the dialog at the bank is unknown.
    Unknown,
}

/// What the application should do about an error: the one thing a user
/// interface matches on. Variants may be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Remedy {
    /// Try again later; nothing needs to change.
    RetryLater,
    /// Try again only when the user starts it, with the PIN entered again:
    /// the bank's answer to a login or synchronisation could not be read and
    /// may have refused the PIN, so an automatic retry could count towards
    /// the bank's lock ([`ProtocolError::UnreadInitialisation`]).
    RetryWithUser,
    /// Ask the user for the PIN again. Never reuse the refused one.
    AskForPin,
    /// Ask the user for a new TAN: submit the order again.
    AskForTan,
    /// Let the user check the order and the account: the bank declined it.
    CheckAccount,
    /// Synchronise the access again.
    Resynchronize,
    /// Choose a TAN method or medium.
    ChooseTanMethod,
    /// Store the new login data, then log in with them: the user or
    /// customer id the bank sent (3072), or the new PIN of a PIN change the
    /// bank confirmed.
    UpdateLoginData,
    /// The user must contact the bank (a lock, an unsupported service, a
    /// security problem).
    ContactBank,
    /// The request itself must change: the application made a mistake.
    FixRequest,
    /// An order is in doubt: let the user find out what became of it and
    /// resolve it; never submit it again automatically. (An order in doubt
    /// whose answer also refused the PIN has the remedy of that refusal;
    /// its [`Error::order_fate`] says it is in doubt all the same.) For
    /// [`Error::OrdersUnsettled`]: acknowledge the accepted orders and
    /// resolve those in doubt.
    Settle,
}

impl Remedy {
    /// What the bank's return codes of a refusal (a rejection, a gone or
    /// ended dialog) ask for beyond its kind, if anything; `aborted` says
    /// the refusal ended the dialog ([`ProtocolError::Aborted`]):
    ///
    /// - 9391 "Neue Kundensystem-ID holen" and 9076 "Namensabgleich
    ///   erforderlich" [Codes B.4]: [`Remedy::Resynchronize`] (the engine
    ///   forgot the system id, or asks for fresh parameter data);
    /// - 9955 (a TAN method or medium the bank does not accept):
    ///   [`Remedy::ChooseTanMethod`] (the engine forgot the medium);
    /// - an ended initialisation with 9075 "starke Authentifizierung
    ///   erforderlich" and the user's methods in 3920 [PINTAN B.4.3.1,
    ///   B.8.2]: [`Remedy::ChooseTanMethod`]; the methods are learned,
    ///   choose one and synchronise again.
    ///
    /// The one rule both the core's and the facade's errors follow.
    pub fn of_refusal(feedback: &FeedbackSet, aborted: bool) -> Option<Self> {
        let has = |code: ReturnCode| feedback.contains(code);
        if has(ReturnCode::NEW_SYSTEM_ID_REQUIRED) || has(ReturnCode::PAYEE_CHECK_REQUIRED) {
            Some(Self::Resynchronize)
        } else if has(ReturnCode::TAN_METHOD_REFUSED)
            || (aborted && has(ReturnCode::SCA_MISSING) && has(ReturnCode::TAN_METHODS))
        {
            Some(Self::ChooseTanMethod)
        } else {
            None
        }
    }
}

impl Error {
    /// What the error did to the dialog.
    ///
    /// The variants classified as [`DialogFate::Alive`] are only ever
    /// returned for a request that was not sent, or for an order or TAN the
    /// bank declined in an answer that kept the dialog open; the drivers
    /// keep the dialog of the access open in exactly these cases.
    pub fn dialog(&self) -> DialogFate {
        match self {
            Self::Rejected(rejection) if !rejection.dialog_ended() => DialogFate::Alive,
            Self::WrongTan(refusal) if !refusal.dialog_ended() => DialogFate::Alive,
            Self::NotOffered(_)
            | Self::Invalid(_)
            | Self::Setup(_)
            | Self::Choice(_)
            | Self::OrdersUnsettled(_)
            | Self::Cancelled
            | Self::State(_)
            | Self::Busy
            | Self::WrongAccess
            | Self::Store(_) => DialogFate::Alive,
            Self::Limit(limit) if matches!(limit.kind(), LimitKind::Pages | LimitKind::Polls) => DialogFate::Alive,
            Self::Transport(error) if error.delivery() == Delivery::NotSent => DialogFate::Alive,
            // Raised while a request is built: nothing was sent.
            Self::Security(SecurityError::Entropy(_) | SecurityError::Encode(_)) => DialogFate::Alive,
            Self::Transport(_) => DialogFate::Unknown,
            Self::InDoubt(doubt) => doubt.dialog(),
            Self::Rejected(_)
            | Self::WrongTan(_)
            | Self::WrongPin(_)
            | Self::AccessLocked(_)
            | Self::NewLoginData(_)
            | Self::Protocol(_)
            | Self::Security(_)
            | Self::DialogGone(_)
            | Self::Limit(_) => DialogFate::Closed,
        }
    }

    /// What the error says about an order: [`OrderFate::InDoubt`] for
    /// [`Error::InDoubt`] and nothing else. Every other error means that
    /// the order of the call was not executed (docs/API.md §4.1).
    ///
    /// **Check it before [`Error::remedy`]**: an order in doubt whose answer
    /// also refused the PIN has the remedy of that refusal (ask for the
    /// PIN), and only `order_fate` says that the order is in doubt.
    pub fn order_fate(&self) -> OrderFate {
        match self {
            Self::InDoubt(_) => OrderFate::InDoubt,
            _ => OrderFate::NotExecuted,
        }
    }

    /// What the application should do. A refusal with 9391 "Neue
    /// Kundensystem-ID holen" (Codes B.4) is [`Remedy::Resynchronize`]: the
    /// engine forgot the refused system id. So is one with 9076
    /// "Namensabgleich erforderlich": the engine asks for fresh parameter
    /// data, which offer the payee check. One with 9955 (a TAN method or,
    /// at Sparkassen, a medium name the bank does not accept) is
    /// [`Remedy::ChooseTanMethod`]: the engine forgot the medium.
    ///
    /// An order in doubt is [`Remedy::Settle`], unless the bank also
    /// refused the credentials ([`InDoubt::credentials_refusal`](crate::outcome::InDoubt::credentials_refusal)):
    /// then the remedy is that refusal's ([`Remedy::AskForPin`] for a wrong
    /// PIN), and [`Error::order_fate`] still says the order is in doubt.
    /// **Check [`Error::order_fate`] first**, then act on the remedy: ask for
    /// the PIN *and* let the user settle the order.
    pub fn remedy(&self) -> Remedy {
        let refusal = matches!(self, Self::Protocol(_) | Self::Rejected(_) | Self::DialogGone(_));
        let aborted = matches!(self, Self::Protocol(ProtocolError::Aborted(_)));
        if let Some(remedy) = self.feedback().filter(|_| refusal).and_then(|f| Remedy::of_refusal(f, aborted)) {
            return remedy;
        }
        match self {
            Self::WrongPin(_) => Remedy::AskForPin,
            Self::Protocol(ProtocolError::UnreadInitialisation(_)) => Remedy::RetryWithUser,
            Self::AccessLocked(_) | Self::Security(_) | Self::NotOffered(_) => Remedy::ContactBank,
            Self::NewLoginData(_) => Remedy::UpdateLoginData,
            Self::WrongTan(_) => Remedy::AskForTan,
            Self::Rejected(_) => Remedy::CheckAccount,
            Self::InDoubt(doubt) => doubt.credentials_refusal().map_or(Remedy::Settle, Self::remedy),
            Self::OrdersUnsettled(_) => Remedy::Settle,
            Self::Setup(SetupRequired::Synchronization) | Self::State(_) => Remedy::Resynchronize,
            Self::Setup(_) | Self::Choice(_) => Remedy::ChooseTanMethod,
            Self::Invalid(_) | Self::WrongAccess => Remedy::FixRequest,
            Self::Transport(_)
            | Self::Protocol(_)
            | Self::Limit(_)
            | Self::Store(_)
            | Self::Cancelled
            | Self::DialogGone(_)
            | Self::Busy => Remedy::RetryLater,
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
            Self::Protocol(ProtocolError::Aborted(feedback) | ProtocolError::Undecided(feedback)) => Some(feedback),
            _ => None,
        }
    }

    /// The accepted deviations from the standard in the bank's answer, if
    /// the error carries one.
    pub fn deviations(&self) -> &[Deviation] {
        match self {
            Self::Rejected(rejection) => rejection.deviations(),
            Self::InDoubt(doubt) => doubt.deviations(),
            _ => &[],
        }
    }

    /// Whether trying again can succeed and cannot duplicate anything: only
    /// when nothing was sent and the cause is transient.
    ///
    /// "Again" means the same call: a request that never left the machine
    /// did not consume its message number and leaves the dialog as it was
    /// ([`Error::dialog`] is [`DialogFate::Alive`]). The answer to a
    /// challenge that could not be sent does not come back as an error at
    /// all: the driver hands the challenge out again
    /// ([`Challenge::not_sent`](crate::sca::Challenge::not_sent)).
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Transport(error) => {
                error.delivery() == Delivery::NotSent && matches!(error.kind(), Kind::Connect | Kind::Timeout)
            }
            _ => false,
        }
    }

    /// Whether the bank refused the answer to a challenge because it no
    /// longer knows its dialog, before it authorised anything, and said
    /// nothing else ([`DialogGone::dialog_unknown`](super::DialogGone::dialog_unknown)):
    /// as [`Error::DialogGone`], or as the cause of a status request in doubt
    /// ([`DoubtReason::StatusUnknown`]). The same answer may be given again in
    /// a new dialog where the bank allows that (PINTAN B.1). Not after a PIN
    /// change or a lock the same codes leave in doubt
    /// ([`DoubtReason::AnswerOpen`]).
    pub(crate) fn is_dialog_gone(&self) -> bool {
        match self {
            Self::DialogGone(gone) => gone.dialog_unknown(),
            Self::InDoubt(doubt) if doubt.reason() == DoubtReason::StatusUnknown => {
                doubt.cause().is_some_and(Self::is_dialog_gone)
            }
            _ => false,
        }
    }
}
