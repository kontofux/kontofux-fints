//! Golden exchanges [Formals C], [PINTAN B.4.3]: the sans-IO engine
//! (`kontofux_fints::dialog`) driven message by message against the vector
//! files under `tests/vectors/dialogs/`. Every request is compared byte for
//! byte with its vector; every vector answer is fed to `receive`.
//!
//! The world is fixed (`support::fixture`): bank `280:12345678`, user
//! `testuser`, PIN `12345`, 4 December 2026 12:00:00, and a fresh
//! `SequenceEntropy` per dialog. Scenarios that need an access that went
//! through the earlier dialogs replay those first ([`synchronised`]).

mod anonymous;
mod decoupled;
mod login_exempt;
mod login_rejected;
mod login_tan;
mod sync;
mod versions;

use std::fmt::Debug;

use kontofux_fints::dialog::{Anonymous, Dialog, Flow, Progress, Transmit};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::TanMethodId;

use crate::support::fixture::{Keyed, SequenceEntropy, credentials, env, setup};
use crate::support::wire::assert_wire_eq;

/// Checks the request against its vector and feeds the answer to the engine.
pub(crate) fn exchange<F: Keyed>(
    transmit: Transmit<F>,
    request: &[u8],
    response: &[u8],
    state: &mut AccessState,
    entropy: &mut SequenceEntropy,
) -> Progress<F> {
    assert_wire_eq(transmit.request(), request);
    let credentials = credentials();
    transmit
        .receive(response, F::keys(&credentials), state, &mut env(entropy))
        .unwrap_or_else(|error| panic!("receive: {error}"))
}

/// The flow is complete.
pub(crate) fn done<F: Flow>(progress: Progress<F>) -> F::Done {
    match progress {
        Progress::Done(done) => done,
        other => panic!("expected the flow to be done, got {other:?}"),
    }
}

/// The user must act.
pub(crate) fn challenge<F: Flow>(progress: Progress<F>) -> F::Challenge {
    match progress {
        Progress::Challenge(challenge) => challenge,
        other => panic!("expected a challenge, got {other:?}"),
    }
}

/// The return codes of a reply, in wire order.
pub(crate) fn codes<'a>(feedback: impl IntoIterator<Item = &'a kontofux_fints::feedback::Feedback>) -> Vec<u16> {
    feedback.into_iter().map(|feedback| feedback.code().get()).collect()
}

/// Fails with the error of a call that should have built a request.
pub(crate) fn built<T, E: Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("the request was not built: {error:?}"))
}

/// The anonymous dialog of [`anonymous`]: BPD version 12.
fn run_anonymous(state: &mut AccessState) {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Anonymous>::open(&setup(), state, &mut env(&mut entropy)));
    let opened = done(exchange(
        transmit,
        vector!("dialogs/anonymous/01-init.request.fints"),
        vector!("dialogs/anonymous/01-init.response.fints"),
        state,
        &mut entropy,
    ));
    let transmit = built(opened.dialog.end(&mut env(&mut entropy)));
    done(exchange(
        transmit,
        vector!("dialogs/anonymous/02-end.request.fints"),
        vector!("dialogs/anonymous/02-end.response.fints"),
        state,
        &mut entropy,
    ));
}

/// The synchronisation of [`sync`]: system id `SYSID0001`, methods 912, 913.
fn run_sync(state: &mut AccessState) {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::synchronize(&setup(), state, &credentials(), &mut env(&mut entropy)));
    let executed = done(exchange(
        transmit,
        vector!("dialogs/sync/01-sync.request.fints"),
        vector!("dialogs/sync/01-sync.response.fints"),
        state,
        &mut entropy,
    ));
    let transmit = built(executed.dialog.end(&credentials(), &mut env(&mut entropy)));
    done(exchange(
        transmit,
        vector!("dialogs/sync/02-end.request.fints"),
        vector!("dialogs/sync/02-end.response.fints"),
        state,
        &mut entropy,
    ));
}

/// An access after the anonymous dialog and the synchronisation, with the
/// TAN method `method` chosen.
pub(crate) fn synchronised(method: u16) -> AccessState {
    let mut state = AccessState::new();
    run_anonymous(&mut state);
    run_sync(&mut state);
    state.select_tan_method(TanMethodId::new(method).unwrap()).unwrap();
    state
}
