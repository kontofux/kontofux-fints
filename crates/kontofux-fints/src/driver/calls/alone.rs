//! Calls with a dialog of their own, which they always end: also after a
//! challenge, once it is answered.

use super::{Concluded, Outcome, abandon, conclude, end_failure, end_quietly, finish};
use crate::dialog::{
    Anonymous, Authenticated, Dialog, Exec, Operation, OperationKind, SyncSummary, Synchronize, TanMedia, TanMedium,
    Transmit, new_login_data,
};
use crate::driver::exchange::{Halt, Options, Settled, exchange};
use crate::driver::slot::Ending;
use crate::driver::{Machine, Next};
use crate::error::{Error, NotOffered};
use crate::feedback::Reply;
use crate::sca::Challenge;
use crate::security::Credentials;
use crate::types::SegmentId;

/// Fetches the bank parameter data in an anonymous dialog and ends it.
pub(crate) fn fetch_bank_parameters<'a>(m: &mut Machine) -> Next<'a, Result<Reply<()>, Error>> {
    let transmit = m.vacant().and_then(|()| m.with_env(Dialog::<Anonymous>::open));
    let transmit = match transmit {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    exchange(m, transmit, (), Options::default()).then(m, |m, driven| {
        let opened = match driven {
            Ok(Settled::Done(opened)) => opened,
            Ok(Settled::Challenge(never)) => match never {},
            Err(halt) => {
                m.close();
                return finish(m, Err(halt.into_error()));
            }
        };
        let mut reply = opened.reply;
        let ended = match m.with_env(|_, _, env| opened.dialog.end(env)) {
            Ok(transmit) => exchange(m, transmit, (), Options::default()).map(m, |driven| driven.map(drop)),
            Err(error) => Next::Ready(Err(Halt::Failed(error))),
        };
        ended.then(m, move |m, ended| {
            m.close();
            if let Err(halt) = ended {
                reply.diagnostics.push(end_failure(halt.into_error()));
            }
            finish(m, Ok(reply))
        })
    })
}

/// Synchronises the access in a dialog of its own, once more with the
/// method the bank's refusal named (PINTAN B.4.3.1).
pub(crate) fn synchronize<'a>(
    m: &mut Machine,
    credentials: &'a Credentials,
) -> Next<'a, Outcome<SyncSummary, Synchronize>> {
    let weak = m.state.selected_tan_method().is_none();
    synchronize_once(m, credentials).then(m, move |m, result| match m.synchronize_again(weak, &result) {
        true => synchronize_once(m, credentials),
        false => Next::Ready(result),
    })
}

fn synchronize_once<'a>(m: &mut Machine, credentials: &'a Credentials) -> Next<'a, Outcome<SyncSummary, Synchronize>> {
    let transmit = m.vacant().and_then(|()| {
        m.with_env(|setup, state, env| Dialog::<Authenticated>::synchronize(setup, state, credentials, env))
    });
    run_alone(m, transmit, credentials)
}

/// Lists the user's TAN media in a dialog of its own and ends it.
pub(crate) fn list_tan_media<'a>(
    m: &mut Machine,
    credentials: &'a Credentials,
) -> Next<'a, Outcome<Vec<TanMedium>, TanMedia>> {
    let transmit = m.vacant().and_then(|()| {
        m.with_env(|setup, state, env| Dialog::<Authenticated>::list_tan_media(setup, state, credentials, env))
    });
    run_alone(m, transmit, credentials)
}

/// Runs a flow that opens a dialog of its own to its end and ends that
/// dialog, also after a challenge once it is answered.
fn run_alone<'a, O: Operation>(
    m: &mut Machine,
    transmit: Result<Transmit<Exec<O>>, Error>,
    credentials: &'a Credentials,
) -> Next<'a, Outcome<O::Output, O>> {
    let transmit = match transmit {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    let options = Options { alone: true, ..Options::default() };
    exchange(m, transmit, credentials, options).then(m, move |m, driven| {
        let ending = Ending::Alone { after: None, changes_credentials: false };
        let concluded = m.executed(driven, ending);
        conclude(m, concluded, credentials)
    })
}

/// Runs `op` alone in a dialog of its own and ends that dialog
/// [PINTAN B.4.3.1]; after a PIN change with the new PIN.
pub(crate) fn manage<'a, O: Operation>(
    m: &mut Machine,
    credentials: &'a Credentials,
    op: O,
) -> Next<'a, Outcome<O::Output, O>> {
    let transmit = m.admit::<O>().and_then(|()| m.vacant()).and_then(|()| {
        m.with_env(|setup, state, env| Dialog::<Authenticated>::open_for(&op, setup, state, credentials, env))
    });
    let transmit = match transmit {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    exchange(m, transmit, credentials, Options::default()).then(m, move |m, driven| match driven {
        Ok(Settled::Done(opened)) => match new_login_data(&opened.reply.feedback) {
            None => execute_alone(m, credentials, opened.dialog, op),
            Some(error) => {
                m.close();
                conclude(m, Concluded::ending(opened.dialog, Err(error)), credentials)
            }
        },
        Ok(Settled::Challenge(challenge)) => {
            let error = authentication_required(&challenge);
            m.close();
            abandon(m, challenge, credentials).then(m, move |m, ()| finish(m, Err(error)))
        }
        Err(halt) => {
            m.close();
            finish(m, Err(halt.into_error()))
        }
    })
}

/// Executes `op` in `dialog`, the dialog opened for it alone.
fn execute_alone<'a, O: Operation>(
    m: &mut Machine,
    credentials: &'a Credentials,
    dialog: Dialog<Authenticated>,
    op: O,
) -> Next<'a, Outcome<O::Output, O>> {
    let after = op.credentials_after();
    let built = m.with_env(|_, state, env| dialog.execute(op, state, credentials, env));
    let transmit = match built {
        Ok(transmit) => transmit,
        Err(refused) => {
            let (dialog, error) = refused.into_parts();
            m.close();
            return end_quietly(m, Some(dialog), credentials).then(m, move |m, ()| finish(m, Err(error)));
        }
    };
    let options = Options { alone: true, ..Options::default() };
    exchange(m, transmit, credentials, options).then(m, move |m, driven| {
        let ending = Ending::Alone { after, changes_credentials: O::KIND == OperationKind::ChangePin };
        let concluded = m.executed(driven, ending);
        conclude(m, concluded, credentials)
    })
}

/// The error for a dialog of its own whose initialisation the bank
/// authenticates only with a challenge (`challenge`): the transaction it
/// names needs an ordinary dialog.
fn authentication_required(challenge: &Challenge<crate::dialog::Login>) -> Error {
    let named = challenge.suspended().next.answer().map(|continuation| continuation.authorised);
    let segment = named.unwrap_or(SegmentId::from_static("HKIDN"));
    Error::NotOffered(NotOffered::AuthenticationRequired { segment })
}
