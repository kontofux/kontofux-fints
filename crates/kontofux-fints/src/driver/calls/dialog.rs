//! The dialog of the access: open it, execute in it, end it.

use super::{Outcome, conclude, end_dialog, finish};
use crate::dialog::{Authenticated, Dialog, Exec, Executed, Login, Operation, Transmit};
use crate::driver::exchange::{Driven, Options, Settled, exchange};
use crate::driver::slot::{DialogState, Ending};
use crate::driver::{Machine, Next};
use crate::error::Error;
use crate::feedback::Reply;
use crate::security::Credentials;

/// Opens the dialog of the access with the TAN method chosen in the state.
pub(crate) fn open<'a>(m: &mut Machine, credentials: &'a Credentials) -> Next<'a, Outcome<(), Login>> {
    let transmit = m
        .vacant()
        .and_then(|()| m.with_env(|setup, state, env| Dialog::<Authenticated>::open(setup, state, credentials, env)));
    let transmit = match transmit {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    exchange(m, transmit, credentials, Options::default()).then(m, move |m, driven| {
        let concluded = m.opened(driven);
        conclude(m, concluded, credentials)
    })
}

/// Runs `op` in the open dialog of the access. A new order is admitted
/// only while the record has room ([`Machine::admit`]).
pub(crate) fn execute<'a, O: Operation>(
    m: &mut Machine,
    credentials: &'a Credentials,
    op: O,
) -> Next<'a, Outcome<O::Output, O>> {
    let dialog = match m.admit::<O>().and_then(|()| m.take_open()) {
        Ok(dialog) => dialog,
        Err(error) => return Next::Ready(Err(error)),
    };
    let transmit = match m.with_env(|_, state, env| dialog.execute(op, state, credentials, env)) {
        Ok(transmit) => transmit,
        Err(refused) => return Next::Ready(Err(m.put_back(refused))),
    };
    exchange(m, transmit, credentials, Options::default()).then(m, move |m, driven| {
        match again::<O>(m, credentials, driven) {
            Ok(transmit) => exchange(m, transmit, credentials, Options::default()).then(m, move |m, driven| {
                let concluded = m.executed(driven, Ending::Keep);
                conclude(m, concluded, credentials)
            }),
            Err(driven) => {
                let concluded = m.executed(driven, Ending::Keep);
                conclude(m, concluded, credentials)
            }
        }
    })
}

/// The request once more with `HKTAN`, if the bank answered it with 9075 for
/// lack of one while the dialog stayed open; otherwise the
/// result as it is. Never an order: the engine keeps only requests that
/// execute none.
fn again<O: Operation>(
    m: &mut Machine,
    credentials: &Credentials,
    driven: Driven<Exec<O>>,
) -> Result<Transmit<Exec<O>>, Driven<Exec<O>>> {
    let executed = match driven {
        Ok(Settled::Done(executed)) if executed.outcome.is_err() && executed.dialog.can_execute_again() => executed,
        other => return Err(other),
    };
    let Executed { dialog, outcome } = executed;
    m.with_env(|_, state, env| dialog.execute_again::<O>(state, credentials, env)).map_err(|refused| {
        let (dialog, _) = refused.into_parts();
        Ok(Settled::Done(Executed { dialog, outcome }))
    })
}

/// Ends the dialog of the access. Without one there is nothing to end and
/// nothing is sent; while a challenge holds it, it is [`Error::Busy`].
pub(crate) fn end<'a>(m: &mut Machine, credentials: &'a Credentials) -> Next<'a, Result<Reply<()>, Error>> {
    if let Err(error) = m.ready() {
        return Next::Ready(Err(error));
    }
    match m.dialog_state() {
        DialogState::Closed => return Next::Ready(Ok(Reply::new(()))),
        DialogState::Suspended => return Next::Ready(Err(Error::Busy)),
        DialogState::Open => {}
    }
    let dialog = match m.take_open() {
        Ok(dialog) => dialog,
        Err(error) => return Next::Ready(Err(error)),
    };
    end_dialog(m, dialog, credentials).then(m, |m, ended| {
        m.close();
        finish(m, ended)
    })
}
