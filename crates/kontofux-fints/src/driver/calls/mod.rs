//! The calls of an access, written once for both drivers: each builds a
//! request with the engine, exchanges it ([`super::exchange`]), decides
//! where the dialog goes ([`super::slot`]), ends a dialog an error left
//! open, and brings the store up to date before it returns.

mod alone;
mod dialog;
// The key calls of the drivers exist with `unstable-rah` only.
#[cfg(feature = "unstable-rah")]
mod keys;
#[cfg(feature = "unstable-rah")]
mod keys_support;
mod resume;

pub(crate) use self::alone::{fetch_bank_parameters, list_tan_media, manage, synchronize};
pub(crate) use self::dialog::{end, execute, open};
#[cfg(feature = "unstable-rah")]
pub(crate) use self::keys::{change_keys, fetch_bank_keys, lock_keys, submit_keys, synchronize_signature_id};
pub(crate) use self::resume::resume;
pub(crate) use super::persist::{acknowledge, discard_challenge, resolve, save};

use super::exchange::{Driven, Halt, Opener, Options, Settled, exchange};
use super::persist::When;
use super::slot::Ending;
use super::{Machine, Next};
use crate::dialog::{Authenticated, Dialog, End, Exec, Login, Open, Operation, OperationKind, Unsent};
use crate::error::{DialogFate, Error};
use crate::feedback::{Diagnostic, EndFailure, FeedbackSet, Reply};
use crate::outcome::OrderFate;
use crate::sca::{Challenge, Step};
use crate::security::Credentials;

/// What a call with an operation returns.
pub(crate) type Outcome<V, O> = Result<Step<Reply<V>, O>, Error>;

/// What a settled flow gives the caller, with the dialog the call must end
/// first: one still open at the bank after an error, or one of its own
/// (`HKEND` on every path that leaves a dialog open, Formals C.4).
pub(crate) struct Concluded<T> {
    result: Result<T, Error>,
    to_end: Option<Dialog<Authenticated>>,
    /// The credentials to end it with, if not those of the call: what a
    /// PIN change leaves the user with.
    end_with: Option<Credentials>,
}

impl<T> Concluded<T> {
    fn kept(result: Result<T, Error>) -> Self {
        Self { result, to_end: None, end_with: None }
    }

    fn ending(dialog: Dialog<Authenticated>, result: Result<T, Error>) -> Self {
        Self { result, to_end: Some(dialog), end_with: None }
    }
}

/// Whether the PIN that signed the order `O` may be one the bank no longer
/// accepts, and no other is known to end the dialog with: after a PIN change,
/// a lock or the lifting of a lock in doubt, and after a confirmed lock.
/// Signing the dialog end with it would count as a wrong PIN [PINTAN C.1.1,
/// C.2.2, C.2.3]. A confirmed PIN change is not meant: its dialog ends with
/// the new PIN ([`Ending`]).
fn pin_spent<O: Operation, T>(outcome: &Result<Reply<T>, Error>) -> bool {
    match outcome {
        Ok(_) => O::KIND == OperationKind::LockPin,
        Err(error) => O::KIND.spends_pin() && error.order_fate() == OrderFate::InDoubt,
    }
}

/// The diagnostic for a dialog that could not be ended after its request
/// had succeeded.
pub(crate) fn end_failure(error: Error) -> Diagnostic {
    let feedback = error.feedback().map_or_else(FeedbackSet::new, Clone::clone);
    Diagnostic::DialogEnd(EndFailure::new(error, feedback))
}

/// Ends `dialog` (Formals C.4: "Jeder Dialog ist durch eine
/// Dialogendenachricht zu beenden") and says whether that worked.
fn end_dialog<'a, K>(m: &mut Machine, dialog: Dialog<Authenticated>, keys: K) -> Next<'a, Result<Reply<()>, Error>>
where
    K: Opener<End<Authenticated>> + 'a,
{
    let transmit = match m.with_env(|_, _, env| dialog.end(keys.keys(), env)) {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    exchange(m, transmit, keys, Options::default()).map(m, |driven| match driven {
        Ok(Settled::Done(reply)) => Ok(reply),
        Ok(Settled::Challenge(never)) => match never {},
        Err(halt) => Err(halt.into_error()),
    })
}

/// Ends a dialog that is no longer needed, best effort: the caller's
/// result is what counts, and the bank times the dialog out if this fails.
fn end_quietly<'a>(
    m: &mut Machine,
    dialog: Option<Dialog<Authenticated>>,
    credentials: &'a Credentials,
) -> Next<'a, ()> {
    match dialog {
        Some(dialog) => end_dialog(m, dialog, credentials).map(m, drop),
        None => Next::Ready(()),
    }
}

/// Ends the dialog a concluded flow hands out, brings the store up to date
/// and notes on a reply what failed on the way. A dialog end that fails
/// does not undo the result: on success it becomes a diagnostic; after an
/// error the error is what counts, and the bank times the dialog out.
fn conclude<'a, V: Send + 'a, O: Operation>(
    m: &mut Machine,
    concluded: Concluded<Step<Reply<V>, O>>,
    credentials: &'a Credentials,
) -> Next<'a, Outcome<V, O>> {
    let Concluded { result, to_end, end_with } = concluded;
    let ended = match (to_end, end_with) {
        (Some(dialog), Some(after)) => end_dialog(m, dialog, after),
        (Some(dialog), None) => end_dialog(m, dialog, credentials),
        (None, _) => Next::Ready(Ok(Reply::new(()))),
    };
    ended.then(m, move |m, ended| {
        let mut result = result;
        if let (Ok(Step::Done(reply)), Err(error)) = (&mut result, ended) {
            reply.diagnostics.push(end_failure(error));
        }
        finish(m, result)
    })
}

/// A call's result that may carry a reply to note diagnostics on.
pub(crate) trait Noted: Send {
    /// Notes on the reply, if there is one, that the store is behind.
    fn note(&mut self, m: &Machine);
}

impl<V: Send, O: Operation> Noted for Outcome<V, O> {
    fn note(&mut self, m: &Machine) {
        if let Ok(Step::Done(reply)) = self {
            m.note(reply);
        }
    }
}

impl<V: Send> Noted for Result<Reply<V>, Error> {
    fn note(&mut self, m: &Machine) {
        if let Ok(reply) = self {
            m.note(reply);
        }
    }
}

/// Brings the store up to date before a call returns and notes on a reply
/// if that failed.
fn finish<'a, R: Noted + 'a>(m: &mut Machine, result: R) -> Next<'a, R> {
    m.persist(When::BeforeReturn).then(m, move |m, _| {
        let mut result = result;
        result.note(m);
        Next::Ready(result)
    })
}

/// Gives up an unanswered login challenge of a dialog the call opened for
/// itself and ends that dialog, best effort: the caller reports why. A
/// login challenge suspends no order.
fn abandon<'a>(m: &mut Machine, challenge: Challenge<Login>, credentials: &'a Credentials) -> Next<'a, ()> {
    let now = m.clock.now();
    let dialog = challenge.into_pending().into_suspended().dialog;
    m.journal.cancelled(dialog.id(), None, now);
    end_quietly(m, Some(dialog), credentials)
}

impl Machine {
    /// Where the dialog goes after a settled operation, and what the caller
    /// gets: the dialog stays open after a result and after a declined
    /// order or TAN, unless the call has a dialog of its own; a challenge
    /// suspends the call; after any other error a dialog still open at the
    /// bank is ended. A request that never left the machine changes
    /// nothing: the dialog is open as before, an answered challenge is
    /// unanswered again.
    fn executed<O: Operation>(
        &mut self,
        driven: Driven<Exec<O>>,
        ending: Ending,
    ) -> Concluded<Step<Reply<O::Output>, O>> {
        match driven {
            Ok(Settled::Done(executed)) => self.done(executed.dialog, executed.outcome, ending),
            Ok(Settled::Challenge(mut challenge)) => {
                self.suspend(&mut challenge, ending.into_after());
                Concluded::kept(Ok(Step::Challenge(challenge)))
            }
            Err(Halt::Unsent(transmit, error)) => match transmit.unsent() {
                Unsent::Dialog(dialog) => self.done(dialog, Err(error), ending),
                Unsent::Challenge(mut challenge) => {
                    challenge.set_not_sent(error);
                    self.suspend(&mut challenge, ending.into_after());
                    Concluded::kept(Ok(Step::Challenge(challenge)))
                }
                Unsent::Nothing => {
                    self.close();
                    Concluded::kept(Err(error))
                }
            },
            // The dialog was consumed with the failed exchange.
            Err(Halt::Failed(error)) => {
                self.close();
                Concluded::kept(Err(error))
            }
        }
    }

    /// The dialog is back with `outcome`. Where the bank may no longer
    /// accept the PIN of the call ([`pin_spent`]), the dialog is given up
    /// without a dialog end, and the bank times it out.
    fn done<T, O: Operation>(
        &mut self,
        dialog: Dialog<Authenticated>,
        outcome: Result<Reply<T>, Error>,
        ending: Ending,
    ) -> Concluded<Step<Reply<T>, O>> {
        if pin_spent::<O, T>(&outcome) {
            self.close();
            return Concluded::kept(outcome.map(Step::Done));
        }
        let alive = outcome.as_ref().err().is_none_or(|error| error.dialog() == DialogFate::Alive);
        let result = outcome.map(Step::Done);
        match ending {
            Ending::Keep if alive => {
                self.keep_open(dialog);
                Concluded::kept(result)
            }
            Ending::Keep => {
                self.close();
                Concluded::ending(dialog, result)
            }
            Ending::Alone { after, changes_credentials } => {
                self.close();
                match (&result, after) {
                    // The new PIN is in force and not known after a restart:
                    // ending with the old one would count as a wrong PIN.
                    (Ok(_), None) if changes_credentials => Concluded::kept(result),
                    (Ok(_), Some(after)) => Concluded { result, to_end: Some(dialog), end_with: Some(after) },
                    _ => Concluded::ending(dialog, result),
                }
            }
        }
    }

    /// Turns a settled dialog initialisation into what `open` returns. A
    /// login answered with 3072 "Neue Anmeldedaten" is ended and reported
    /// [Codes C.6].
    fn opened(&mut self, driven: Driven<Open<Authenticated>>) -> Concluded<Step<Reply<()>, Login>> {
        match driven.map_err(Halt::into_error) {
            Ok(Settled::Done(opened)) => match crate::dialog::new_login_data(&opened.reply.feedback) {
                Some(error) => {
                    self.close();
                    Concluded::ending(opened.dialog, Err(error))
                }
                None => {
                    self.keep_open(opened.dialog);
                    Concluded::kept(Ok(Step::Done(opened.reply)))
                }
            },
            Ok(Settled::Challenge(mut challenge)) => {
                self.suspend(&mut challenge, None);
                Concluded::kept(Ok(Step::Challenge(challenge)))
            }
            Err(error) => {
                self.close();
                Concluded::kept(Err(error))
            }
        }
    }
}
