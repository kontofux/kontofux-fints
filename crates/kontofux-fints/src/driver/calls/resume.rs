//! Answering a challenge: one call for every challenge of the access,
//! whichever call it suspends, in this process or after a restart.
//!
//! When the bank no longer knows the dialog of the challenge and says
//! nothing else, the same answer is given in a new dialog where its
//! `HITANS` allow the two steps of an order in different dialogs (PINTAN
//! B.1, R 17; docs/ARCHITECTURE.md §10.3). Never for a PIN change, a lock or
//! the lifting of one: the new dialog would open with a PIN the bank may not
//! accept.

use super::{Concluded, Outcome, abandon, conclude, end_quietly};
use crate::dialog::{
    Authenticated, Dialog, Exec, Executed, Operation, OperationKind, OrderIntent, Unanswered, new_login_data,
};
use crate::driver::exchange::{Driven, Halt, Options, Settled, exchange};
use crate::driver::slot::Ending;
use crate::driver::{Machine, Next};
use crate::error::{Error, ProtocolError};
use crate::journal::IntentId;
use crate::outcome::InDoubt;
use crate::sca::{Challenge, Resume, Retry, Step};
use crate::security::Credentials;

/// Answers the challenge of `resume`.
pub(crate) fn resume<'a, O: Operation>(
    m: &mut Machine,
    credentials: &'a Credentials,
    resume: Resume<O>,
) -> Next<'a, Outcome<O::Output, O>> {
    let ending = match m.claim(&resume) {
        Ok(ending) => ending,
        Err(error) => return Next::Ready(Err(error)),
    };
    let retry = resume.retry(&m.state);
    let initialisation = resume.initialisation();
    let transmit = match m.with_env(|setup, _, env| Dialog::<Authenticated>::resume(resume, setup, credentials, env)) {
        Ok(transmit) => transmit,
        Err(Unanswered::Cancelled { dialog, in_doubt }) => {
            let now = m.clock.now();
            let doubted = m.journal.cancelled(dialog.id(), in_doubt.as_ref(), now);
            let ends = initialisation || ending.alone();
            // The user may have approved a PIN change or a lock already, and
            // a lock that was to be lifted is still there unless the user
            // did: nothing more is sent with the PIN of the dialog.
            let spent = O::KIND == OperationKind::UnlockPin || (in_doubt.is_some() && O::KIND.spends_pin());
            let error = cancelled(in_doubt.as_ref().zip(doubted), !(ends || spent));
            let concluded = match ends {
                _ if spent => {
                    m.close();
                    Concluded::kept(Err(error))
                }
                true => {
                    m.close();
                    Concluded::ending(dialog, Err(error))
                }
                false => {
                    m.keep_open(dialog);
                    Concluded::kept(Err(error))
                }
            };
            return conclude(m, concluded, credentials);
        }
        Err(Unanswered::Refused(challenge)) => return Next::Ready(m.refused(challenge, ending)),
    };
    let options = Options { alone: ending.alone(), ..Options::default() };
    exchange(m, transmit, credentials, options).then(m, move |m, driven| match retry.filter(|_| forgotten(&driven)) {
        Some(retry) => answer_elsewhere(m, credentials, retry, driven, ending),
        None => {
            let concluded = match initialisation {
                true => m.login_answered(driven, ending),
                false => m.executed(driven, ending),
            };
            conclude(m, concluded, credentials)
        }
    })
}

/// The error of a cancelled challenge. A cancelled decoupled approval of an
/// order is an order in doubt: the user may have approved it on the other
/// device [PINTAN B.4.2.2], and the record lists it so; the error says the
/// same ([`DoubtReason::ChallengeDropped`](crate::outcome::DoubtReason::ChallengeDropped)),
/// and whether the dialog is kept.
fn cancelled(doubted: Option<(&OrderIntent, IntentId)>, dialog_kept: bool) -> Error {
    let Some((order, id)) = doubted else { return Error::Cancelled };
    let mut doubt = InDoubt::approval_dropped(order, dialog_kept);
    doubt.set_intent(id);
    Error::InDoubt(doubt)
}

impl Machine {
    /// The answer to a login's challenge. A login whose answer failed (a
    /// refused approval or TAN) has no dialog to go on in: where the bank
    /// keeps it (no 9800), it is ended quietly, never kept as the access's
    /// open dialog [Formals C.4 "Jeder Dialog ist durch eine
    /// Dialogendenachricht zu beenden"].
    fn login_answered<O: Operation>(
        &mut self,
        driven: Driven<Exec<O>>,
        ending: Ending,
    ) -> Concluded<Step<crate::feedback::Reply<O::Output>, O>> {
        match driven {
            Ok(Settled::Done(Executed { dialog, outcome: Err(error) })) => {
                self.close();
                Concluded::ending(dialog, Err(error))
            }
            other => self.executed(other, ending),
        }
    }

    /// An answer refused before anything was sent hands its challenge back,
    /// with the reason in [`Challenge::not_sent`]; one for another
    /// access is refused, and its challenge is not this access's to keep.
    fn refused<O: Operation>(&mut self, mut challenge: Challenge<O>, ending: Ending) -> Outcome<O::Output, O> {
        if matches!(challenge.not_sent(), Some(Error::WrongAccess)) {
            self.unclaim();
            return Err(Error::WrongAccess);
        }
        self.suspend(&mut challenge, ending.into_after());
        Ok(Step::Challenge(challenge))
    }
}

/// Whether a flow ended because the bank no longer knows the dialog of an
/// answer, before it authorised anything, and said nothing else: the case a
/// [`Retry`] is for. Giving the same answer for the same order reference
/// again cannot execute the order twice.
fn forgotten<O: Operation>(driven: &Driven<Exec<O>>) -> bool {
    match driven {
        Err(Halt::Failed(error)) => error.is_dialog_gone(),
        Ok(Settled::Done(Executed { outcome: Err(error), .. })) => error.is_dialog_gone(),
        _ => false,
    }
}

/// Takes the dialog out of a flow that finished with an error while its
/// dialog is still open at the bank, so that it can be ended; the flow
/// becomes the failure it is.
fn detach<O: Operation>(driven: Driven<Exec<O>>) -> (Driven<Exec<O>>, Option<Dialog<Authenticated>>) {
    match driven {
        Ok(Settled::Done(Executed { dialog, outcome: Err(error) })) => (Err(Halt::Failed(error)), Some(dialog)),
        other => (other, None),
    }
}

/// Gives the answer of `retry` again in a new dialog. The first attempt's
/// result `driven` is what the call returns if no new dialog can be opened
/// without a challenge of its own; a refused PIN is reported, never tried
/// again. The repeat's answer may replace the intent the first attempt left
/// in doubt ([`Options::supersedes`]).
fn answer_elsewhere<'a, O: Operation>(
    m: &mut Machine,
    credentials: &'a Credentials,
    retry: Retry<O>,
    driven: Driven<Exec<O>>,
    ending: Ending,
) -> Next<'a, Outcome<O::Output, O>> {
    let (failed, gone) = detach(driven);
    let previous = match &failed {
        Err(Halt::Failed(Error::InDoubt(doubt))) => doubt.intent(),
        _ => None,
    };
    end_quietly(m, gone, credentials).then(m, move |m, ()| {
        let opened = m.with_env(|setup, state, env| Dialog::<Authenticated>::open(setup, state, credentials, env));
        let Ok(transmit) = opened else { return give_up(m, failed, ending, credentials) };
        exchange(m, transmit, credentials, Options::default()).then(m, move |m, opened| match opened {
            Ok(Settled::Done(opened)) => match new_login_data(&opened.reply.feedback) {
                None => {
                    let retried = Retried { retry, previous, failed, ending };
                    continue_there(m, credentials, opened.dialog, retried)
                }
                Some(error) => end_quietly(m, Some(opened.dialog), credentials)
                    .then(m, move |m, ()| give_up(m, with_refusal(failed, error), ending, credentials)),
            },
            Ok(Settled::Challenge(challenge)) => {
                abandon(m, challenge, credentials).then(m, move |m, ()| give_up(m, failed, ending, credentials))
            }
            Err(halt) => match halt.into_error() {
                error if refuses_login(&error) => give_up(m, with_refusal(failed, error), ending, credentials),
                _ => give_up(m, failed, ending, credentials),
            },
        })
    })
}

/// Whether the new dialog's login failed in a way the user must act on: a
/// refused PIN or a lock, new login data [Codes C.6 3072], or an answer that
/// could not be read and may have refused the PIN.
/// Hiding it behind the first attempt's error would invite a retry with the
/// same PIN.
fn refuses_login(error: &Error) -> bool {
    matches!(
        error,
        Error::WrongPin(_)
            | Error::AccessLocked(_)
            | Error::NewLoginData(_)
            | Error::Protocol(ProtocolError::UnreadInitialisation(_))
    )
}

/// The first attempt's result after the new dialog's login failed as
/// [`refuses_login`] says: an order in doubt stays in doubt and carries the
/// failure ([`InDoubt::credentials_refusal`](crate::outcome::InDoubt::credentials_refusal)),
/// anything else becomes the failure.
fn with_refusal<O: Operation>(failed: Driven<Exec<O>>, refusal: Error) -> Driven<Exec<O>> {
    match failed {
        Err(Halt::Failed(Error::InDoubt(doubt))) => {
            Err(Halt::Failed(Error::InDoubt(doubt.with_credentials_refusal(refusal))))
        }
        _ => Err(Halt::Failed(refusal)),
    }
}

/// What the repeat in a new dialog carries.
struct Retried<O: Operation> {
    retry: Retry<O>,
    previous: Option<IntentId>,
    failed: Driven<Exec<O>>,
    ending: Ending,
}

/// Gives the answer again in `dialog`, a dialog just opened for it.
fn continue_there<'a, O: Operation>(
    m: &mut Machine,
    credentials: &'a Credentials,
    dialog: Dialog<Authenticated>,
    retried: Retried<O>,
) -> Next<'a, Outcome<O::Output, O>> {
    let Retried { retry, previous, failed, ending } = retried;
    let resume = match retry.into_resume() {
        Ok(resume) => resume,
        Err(_) => {
            return end_quietly(m, Some(dialog), credentials)
                .then(m, move |m, ()| give_up(m, failed, ending, credentials));
        }
    };
    let built = m.with_env(|_, state, env| dialog.continue_in(resume, state, credentials, env));
    let transmit = match built {
        Ok(transmit) => transmit,
        Err(refused) => {
            let (dialog, _) = refused.into_parts();
            return end_quietly(m, Some(dialog), credentials)
                .then(m, move |m, ()| give_up(m, failed, ending, credentials));
        }
    };
    let options = Options { alone: ending.alone(), supersedes: previous, repeat: true };
    exchange(m, transmit, credentials, options).then(m, move |m, driven| {
        let concluded = m.executed(driven, ending);
        conclude(m, concluded, credentials)
    })
}

/// The repeat did not happen: the first attempt's result is the call's.
fn give_up<'a, O: Operation>(
    m: &mut Machine,
    failed: Driven<Exec<O>>,
    ending: Ending,
    credentials: &'a Credentials,
) -> Next<'a, Outcome<O::Output, O>> {
    let concluded = m.executed(failed, ending);
    conclude(m, concluded, credentials)
}
