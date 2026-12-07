//! The key-management calls of RAH-10 (HBCI B.6.2): each runs the
//! key-management dialog it needs to its end.

use super::keys_support::{adopt_if_in_use, check_staged, may_probe};
use super::{end_dialog, end_failure, end_quietly, finish};
use crate::dialog::{Anonymous, Authenticated, Dialog, KeyFlow, KeyManagement, Transmit, new_login_data};
use crate::driver::exchange::{Halt, Options, Settled, exchange};
use crate::driver::{Machine, Next};
use crate::error::{Error, NotOffered};
use crate::feedback::Reply;
use crate::rah::{FetchedBankKeys, KeysChanged, KeysLocked, KeysSubmitted, LockReason, SignatureId};
use crate::security::Credentials;
use crate::types::SegmentId;

type Replied<'a, T> = Next<'a, Result<Reply<T>, Error>>;

/// Fetches the bank's public keys in the anonymous dialog of HBCI B.6.2.2
/// and ends it.
pub(crate) fn fetch_bank_keys<'a>(m: &mut Machine) -> Replied<'a, FetchedBankKeys> {
    let built = m.vacant().and_then(|()| m.with_env(Dialog::<Anonymous>::request_bank_keys));
    let transmit = match built {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    exchange(m, transmit, (), Options::default()).then(m, |m, driven| {
        let fetched = match driven {
            Ok(Settled::Done(fetched)) => fetched,
            Ok(Settled::Challenge(never)) => match never {},
            Err(halt) => {
                m.close();
                return finish(m, Err(halt.into_error()));
            }
        };
        let mut reply = fetched.reply;
        let ended = match m.with_env(|_, _, env| fetched.dialog.end(env)) {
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

/// Submits the user's public keys for the first time (HBCI B.6.2.3).
pub(crate) fn submit_keys<'a>(m: &mut Machine, credentials: &'a Credentials) -> Replied<'a, KeysSubmitted> {
    let built = m.vacant().and_then(|()| {
        m.with_env(|setup, state, env| Dialog::<Authenticated>::submit_keys(setup, state, credentials, env))
    });
    key_dialog(m, built, credentials)
}

/// Synchronises the signature id of the medium (Formals C.8, mode 2).
pub(crate) fn synchronize_signature_id<'a>(
    m: &mut Machine,
    credentials: &'a Credentials,
) -> Replied<'a, Option<SignatureId>> {
    let built = m.vacant().and_then(|()| {
        m.with_env(|setup, state, env| {
            Dialog::<Authenticated>::synchronize_signature_id(setup, state, credentials, env)
        })
    });
    key_dialog(m, built, credentials)
}

/// Changes the user's keys to the staged ones (HBCI B.6.2.1), completing a
/// change the bank took already where it did.
pub(crate) fn change_keys<'a>(m: &mut Machine, credentials: &'a Credentials) -> Replied<'a, KeysChanged> {
    if let Err(error) = check_staged(credentials) {
        return Next::Ready(Err(error));
    }
    open_alone(m, credentials).then(m, move |m, opened| {
        let dialog = match opened {
            Ok(dialog) => dialog,
            Err(refused) if may_probe(&refused, credentials) => {
                let built = m.with_env(|setup, state, env| {
                    Dialog::<Authenticated>::probe_key_change(setup, state, credentials, env)
                });
                return key_dialog(m, built, credentials).map(m, |probed| probed.map_err(|_| refused));
            }
            Err(error) => return Next::Ready(Err(error)),
        };
        match adopt_if_in_use(credentials) {
            Ok(Some(reply)) => end_adopted(m, dialog, credentials, reply),
            Ok(None) => {
                let built = m.with_env(|_, state, env| dialog.change_keys(state, credentials, env));
                refused_or_run(m, built, credentials)
            }
            Err(error) => {
                m.close();
                end_quietly(m, Some(dialog), credentials).then(m, move |m, ()| finish(m, Err(error)))
            }
        }
    })
}

/// Ends the dialog in which the bank answered for the staged encryption
/// key: the change had taken effect. A failing end becomes a diagnostic.
fn end_adopted<'a>(
    m: &mut Machine,
    dialog: Dialog<Authenticated>,
    credentials: &'a Credentials,
    mut reply: Reply<KeysChanged>,
) -> Replied<'a, KeysChanged> {
    end_dialog(m, dialog, credentials).then(m, move |m, ended| {
        m.close();
        if let Err(error) = ended {
            reply.diagnostics.push(end_failure(error));
        }
        finish(m, Ok(reply))
    })
}

/// Locks all the user's keys (HBCI B.6.2.4) in a dialog of its own.
pub(crate) fn lock_keys<'a>(
    m: &mut Machine,
    credentials: &'a Credentials,
    reason: LockReason,
) -> Replied<'a, KeysLocked> {
    open_alone(m, credentials).then(m, move |m, opened| match opened {
        Ok(dialog) => {
            let built = m.with_env(|_, state, env| dialog.lock_keys(reason, state, credentials, env));
            refused_or_run(m, built, credentials)
        }
        Err(error) => Next::Ready(Err(error)),
    })
}

/// Runs a key-management request built in an open dialog, or ends the
/// dialog of one that was refused before sending.
fn refused_or_run<'a, K: KeyManagement + 'a>(
    m: &mut Machine,
    built: Result<Transmit<KeyFlow<K>>, crate::dialog::Refused<Dialog<Authenticated>>>,
    credentials: &'a Credentials,
) -> Replied<'a, K::Output>
where
    K::Output: Send + 'a,
{
    match built {
        Ok(transmit) => key_dialog(m, Ok(transmit), credentials),
        Err(refused) => {
            let (dialog, error) = refused.into_parts();
            m.close();
            end_quietly(m, Some(dialog), credentials).then(m, move |m, ()| finish(m, Err(error)))
        }
    }
}

/// Opens a dialog for a key-management message. A key dialog never needs
/// the user (RAH has no TAN, HBCI B.1.1); a bank that demands strong
/// authentication all the same is refused.
fn open_alone<'a>(m: &mut Machine, credentials: &'a Credentials) -> Next<'a, Result<Dialog<Authenticated>, Error>> {
    let built = m
        .vacant()
        .and_then(|()| m.with_env(|setup, state, env| Dialog::<Authenticated>::open(setup, state, credentials, env)));
    let transmit = match built {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    exchange(m, transmit, credentials, Options::default()).then(m, move |m, driven| match driven {
        Ok(Settled::Done(opened)) => match new_login_data(&opened.reply.feedback) {
            None => Next::Ready(Ok(opened.dialog)),
            Some(error) => {
                m.close();
                end_quietly(m, Some(opened.dialog), credentials).then(m, move |m, ()| refused(m, error))
            }
        },
        Ok(Settled::Challenge(challenge)) => {
            let segment = SegmentId::from_static("HKIDN");
            let error = Error::NotOffered(NotOffered::AuthenticationRequired { segment });
            m.close();
            super::abandon(m, challenge, credentials).then(m, move |m, ()| refused(m, error))
        }
        Err(halt) => {
            m.close();
            refused(m, halt.into_error())
        }
    })
}

/// A dialog that could not be opened: the store is brought up to date.
fn refused<'a>(m: &mut Machine, error: Error) -> Next<'a, Result<Dialog<Authenticated>, Error>> {
    m.persist(crate::driver::persist::When::BeforeReturn).map(m, move |_| Err(error))
}

/// Sends a key-management message, reads its result and ends its dialog. A
/// dialog end that fails does not undo the result: it becomes a
/// diagnostic.
fn key_dialog<'a, K: KeyManagement + 'a>(
    m: &mut Machine,
    built: Result<Transmit<KeyFlow<K>>, Error>,
    credentials: &'a Credentials,
) -> Replied<'a, K::Output>
where
    K::Output: Send + 'a,
{
    let transmit = match built {
        Ok(transmit) => transmit,
        Err(error) => return Next::Ready(Err(error)),
    };
    m.opening();
    exchange(m, transmit, credentials, Options::default()).then(m, move |m, driven| {
        let done = match driven {
            Ok(Settled::Done(done)) => done,
            Ok(Settled::Challenge(never)) => match never {},
            Err(halt) => {
                m.close();
                return finish(m, Err(halt.into_error()));
            }
        };
        let mut reply = done.reply;
        end_dialog(m, done.dialog, credentials).then(m, move |m, ended| {
            m.close();
            if let Err(error) = ended {
                reply.diagnostics.push(end_failure(error));
            }
            finish(m, Ok(reply))
        })
    })
}
