//! The calls of the dialog and of the access itself: login (with a new
//! synchronisation where the bank asks for one), synchronisation, the TAN
//! media, the PIN change and the PIN lock [PINTAN C.1.1, C.1.2].
//!
//! # The new PIN while the change waits
//!
//! The protocol library keeps no PIN, and the challenge of a PIN change
//! holds none. The facade keeps the new PIN in the plan of the call from
//! `change_pin` until the bank confirmed the change, in credentials that
//! are erased when they are dropped: when the call fails, or its challenge
//! is dropped. The confirmation ends the dialog with them (where the
//! facade opened it) and hands them to the application. **The application
//! keeps its own copy of the new PIN** until the change is settled: a
//! confirmation after the facade's copy is gone (a challenge resumed after
//! a restart) is [`Error::PinChanged`]: the change stands.

use kontofux_fints::client::DialogState;
use kontofux_fints::error::Remedy;
use kontofux_fints::feedback::{Diagnostic, EndFailure, FeedbackSet, Reply, ReturnCode};
use kontofux_fints::op::{ChangePin, LockPin, Login, TanMedia};
use kontofux_fints::sca::Credentials;
use kontofux_fints::types::Pin;

use crate::error::Error;
use crate::plan::{Call, Need, Plan, Request, Single, Start, Steps, Turn, sealed};

/// The login, with one new synchronisation where the bank refuses the
/// system id (9391, [`Remedy::Resynchronize`]).
pub(crate) struct LoginSteps {
    /// The refusal that started a new synchronisation.
    refused: Option<kontofux_fints::Error>,
    /// Whether the login synchronised once already.
    resynchronized: bool,
}

/// `login`.
pub(crate) fn login() -> Start<Login> {
    Start::new(Need::Closed, LoginSteps::new(), Call::Open(std::convert::identity))
}

impl LoginSteps {
    fn new() -> Self {
        Self { refused: None, resynchronized: false }
    }
}

impl Steps<Login> for LoginSteps {
    fn answer(&mut self, reply: Reply<()>) -> Result<Turn<Login>, Error> {
        Ok(Turn::Done(reply))
    }

    /// A system id the bank refused (9391 "Neue Kundensystem-ID holen",
    /// [Codes B.4]) is synchronised again once, then the login is repeated
    /// as `Remedy::Resynchronize` says. An access that
    /// was never synchronised is not: its first synchronisation is the
    /// application's, which then chooses the TAN method.
    fn failed(&mut self, error: kontofux_fints::Error) -> Result<Turn<Login>, Error> {
        let refused_by_bank =
            error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::NEW_SYSTEM_ID_REQUIRED));
        if self.resynchronized || error.remedy() != Remedy::Resynchronize || !refused_by_bank {
            return Err(error.into());
        }
        self.resynchronized = true;
        self.refused = Some(error);
        Ok(Turn::Call(Call::Resynchronize))
    }

    /// After the synchronisation, the login again. A synchronisation that
    /// failed is the call's error: a refused PIN, a lock or new login data
    /// must reach the application as such, never hidden behind the 9391
    /// refusal, whose remedy would send the same PIN again.
    /// Only a synchronisation that needs the user (its challenge was
    /// dropped: a bank that demands a TAN or an approval for it, so the
    /// user may see a push that leads nowhere) leaves
    /// the original refusal, whose remedy tells the application to
    /// synchronise; that synchronisation then answers its challenge.
    fn synchronized(&mut self, result: Result<bool, kontofux_fints::Error>) -> Result<Turn<Login>, Error> {
        let refused = self.refused.take();
        match (result, refused) {
            (Ok(true), _) => Ok(Turn::Call(Call::Open(std::convert::identity))),
            (Err(error), _) => Err(error.into()),
            (Ok(false), Some(refused)) => Err(refused.into()),
            (Ok(false), None) => Err(Error::Busy),
        }
    }
}

impl sealed::Sealed for Login {
    fn alone() -> Option<Plan<Self>> {
        Some(Box::new(LoginSteps::new()))
    }
}

impl Request for Login {
    type Value = ();
}

/// Whether a failed synchronisation should be followed by an anonymous
/// dialog for the bank parameter data: the refusal brought none, so the
/// access has no TAN methods to choose from. Banks without a personalised
/// one-step dialog (Deutsche Bank, Postbank, norisbank) are served by the
/// methods of the parameter data [PINTAN B.4.3.1]. Never after a refusal
/// of the credentials.
pub(crate) fn needs_parameters(state: &kontofux_fints::state::AccessState, error: &Error) -> bool {
    let credentials = matches!(error, Error::WrongPin(_) | Error::AccessLocked(_) | Error::NewLoginData(_));
    state.bank().is_none() && !credentials && !matches!(error, Error::Busy)
}

/// `synchronize`: in a dialog of its own.
pub(crate) fn synchronize() -> Start<kontofux_fints::op::Synchronize> {
    Start::new(Need::Closed, Single::new(), Call::Synchronize(std::convert::identity))
}

/// `tan_media`: in the open dialog, or in one of its own.
pub(crate) fn tan_media(dialog: DialogState) -> Start<TanMedia> {
    let call = match dialog {
        DialogState::Open => Call::Execute(TanMedia::all()),
        _ => Call::ListTanMedia(std::convert::identity),
    };
    Start::new(Need::Any, Single::new(), call)
}

/// A PIN change: in the open dialog, which the facade then ends with the
/// new PIN [PINTAN B.4.3.1.1], or in a dialog of its own (a PIN the bank
/// demands to be changed before any login, 3916), which the access ends.
pub(crate) struct PinSteps {
    new: Option<Credentials>,
    alone: bool,
    reply: Option<Reply<()>>,
}

/// `change_pin`.
pub(crate) fn change_pin(dialog: DialogState, new_pin: Pin) -> Start<ChangePin> {
    let change = ChangePin::new(&new_pin);
    let alone = dialog != DialogState::Open;
    let plan = PinSteps { new: Some(Credentials::pin(new_pin)), alone, reply: None };
    let call = if alone { Call::Manage(change) } else { Call::Execute(change) };
    Start::new(Need::Any, plan, call)
}

impl Steps<ChangePin> for PinSteps {
    /// The bank confirmed the change: the dialog ends with the new PIN,
    /// which goes back to the application. Without it (a challenge resumed
    /// in a new process) the change stands all the same.
    fn answer(&mut self, reply: Reply<()>) -> Result<Turn<ChangePin>, Error> {
        let Some(credentials) = self.new.take() else { return Err(Error::PinChanged(Box::new(reply))) };
        if self.alone {
            return Ok(Turn::Done(reply.map(|()| credentials)));
        }
        self.reply = Some(reply);
        Ok(Turn::Call(Call::End(Some(credentials))))
    }

    /// A dialog end that failed is a diagnostic of the change, which stands.
    fn ended(
        &mut self,
        result: Result<Reply<()>, kontofux_fints::Error>,
        credentials: Option<Credentials>,
    ) -> Result<Turn<ChangePin>, Error> {
        let mut reply = self.reply.take().ok_or(Error::Busy)?;
        if let Err(error) = result {
            reply.push_diagnostic(end_failure(error));
        }
        let credentials = credentials.ok_or(Error::Busy)?;
        Ok(Turn::Done(reply.map(|()| credentials)))
    }
}

impl sealed::Sealed for ChangePin {
    fn alone() -> Option<Plan<Self>> {
        Some(Box::new(PinSteps { new: None, alone: false, reply: None }))
    }
}

impl Request for ChangePin {
    type Value = Credentials;
}

/// A PIN lock [PINTAN C.1.2]: in a dialog of its own, or in the open
/// dialog, which then ends (nothing works with a locked PIN).
pub(crate) struct LockSteps {
    reply: Option<Reply<()>>,
    alone: bool,
}

/// `lock_pin`.
pub(crate) fn lock_pin(dialog: DialogState) -> Start<LockPin> {
    let alone = dialog != DialogState::Open;
    let call = if alone { Call::Manage(LockPin::new()) } else { Call::Execute(LockPin::new()) };
    Start::new(Need::Any, LockSteps { reply: None, alone }, call)
}

impl Steps<LockPin> for LockSteps {
    fn answer(&mut self, reply: Reply<()>) -> Result<Turn<LockPin>, Error> {
        if self.alone {
            return Ok(Turn::Done(reply));
        }
        self.reply = Some(reply);
        Ok(Turn::Call(Call::End(None)))
    }

    fn ended(
        &mut self,
        result: Result<Reply<()>, kontofux_fints::Error>,
        _credentials: Option<Credentials>,
    ) -> Result<Turn<LockPin>, Error> {
        let mut reply = self.reply.take().ok_or(Error::Busy)?;
        if let Err(error) = result {
            reply.push_diagnostic(end_failure(error));
        }
        Ok(Turn::Done(reply))
    }
}

impl sealed::Sealed for LockPin {
    fn alone() -> Option<Plan<Self>> {
        Some(Box::new(LockSteps { reply: None, alone: true }))
    }
}

impl Request for LockPin {
    type Value = ();
}

/// A dialog end that failed after the call that ended it, as a diagnostic
/// of the call's reply.
fn end_failure(error: kontofux_fints::Error) -> Diagnostic {
    let feedback = error.feedback().cloned().unwrap_or_else(FeedbackSet::new);
    Diagnostic::DialogEnd(EndFailure::new(error, feedback))
}

#[cfg(test)]
mod tests {
    use kontofux_fints::feedback::Reply;

    use super::*;

    #[test]
    fn a_confirmed_change_without_the_new_pin_is_reported_as_changed() {
        // [PINTAN C.1.1 b)] the bank's confirmation makes the new PIN the
        // valid one: a plan without it must not report "nothing was sent".
        let mut plan = PinSteps { new: None, alone: false, reply: None };
        let answered = plan.answer(Reply::new(()));
        assert!(matches!(answered, Err(Error::PinChanged(_))));
    }

    #[test]
    fn a_confirmed_change_ends_the_dialog_with_the_new_pin() {
        let start = change_pin(DialogState::Open, Pin::new("54321".to_owned()));
        let mut plan = start.plan;
        let Ok(Turn::Call(Call::End(Some(_)))) = plan.answer(Reply::new(())) else { panic!("the dialog ends") };
        let ended = plan.ended(Ok(Reply::new(())), Some(Credentials::pin(Pin::new("54321".to_owned()))));
        assert!(matches!(ended, Ok(Turn::Done(_))));
    }

    #[test]
    fn a_login_resynchronises_once_for_a_refused_system_id() {
        let mut plan = LoginSteps::new();
        assert!(matches!(plan.failed(kontofux_fints::Error::Busy), Err(Error::Busy)), "other errors pass");
        assert!(matches!(plan.synchronized(Ok(true)), Ok(Turn::Call(Call::Open(_)))));
    }
}
