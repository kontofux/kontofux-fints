//! [PINTAN B.4.3.4] dialog initialisation with a decoupled method: HKTAN #7
//! process 4, 3955 and the instructions in HITAN, status requests with
//! HKTAN process S until the approval (3956 while pending), then the signed
//! dialog end.

use std::time::Duration;

use kontofux_fints::dialog::{Authenticated, Dialog, Exec, Login, Progress};
use kontofux_fints::sca::{Challenge, DecoupledChallenge};
use kontofux_fints::state::AccessState;

use super::{built, challenge, codes, done, exchange, synchronised};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};

fn decoupled(challenge: Challenge<Login>) -> DecoupledChallenge<Login> {
    match challenge {
        Challenge::Decoupled(decoupled) => decoupled,
        other => panic!("expected a decoupled challenge, got {other:?}"),
    }
}

/// Schritt 1a and 1b.
fn open(state: &mut AccessState, entropy: &mut SequenceEntropy) -> DecoupledChallenge<Login> {
    let transmit = built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(entropy)));
    decoupled(challenge(exchange(
        transmit,
        vector!("dialogs/decoupled/01-init.request.fints"),
        vector!("dialogs/decoupled/01-init.response.fints"),
        state,
        entropy,
    )))
}

/// Schritt 2a: one status request.
fn poll(
    pending: DecoupledChallenge<Login>,
    request: &[u8],
    response: &[u8],
    state: &mut AccessState,
    entropy: &mut SequenceEntropy,
) -> Progress<Exec<Login>> {
    let transmit = built(Dialog::resume(pending.poll(), &setup(), &credentials(), &mut env(entropy)));
    exchange(transmit, request, response, state, entropy)
}

#[test]
fn the_initialisation_asks_for_an_approval_on_another_device() {
    // [PINTAN B.4.3.4] Schritt 1b: 3955, instructions in the challenge;
    // [D "Wartezeit vor erster Statusabfrage"] 2 s, at most 5 polls.
    let mut state = synchronised(913);
    let pending = open(&mut state, &mut SequenceEntropy::new());
    let prompt = pending.prompt();
    assert_eq!(prompt.text(), "Bitte bestätigen Sie die Anmeldung in Ihrer App.");
    assert_eq!(prompt.wait(), Duration::from_secs(2));
    assert_eq!(prompt.polls_left(), Some(5));
    assert!(prompt.automatic_polling_allowed());
    assert!(!prompt.wait_for_push());
}

#[test]
fn a_pending_approval_is_asked_for_again() {
    // [PINTAN B.4.3.4] Schritt 2a: HKTAN process S with the order reference,
    // no TAN in the tail; Schritt 2b: 3956 while the approval is pending.
    let mut state = synchronised(913);
    let mut entropy = SequenceEntropy::new();
    let pending = open(&mut state, &mut entropy);
    let progress = poll(
        pending,
        vector!("dialogs/decoupled/02-poll.request.fints"),
        vector!("dialogs/decoupled/02-poll.response.fints"),
        &mut state,
        &mut entropy,
    );
    let again = decoupled(challenge(progress));
    assert_eq!(again.prompt().polls_left(), Some(4));
    assert_eq!(again.prompt().wait(), Duration::from_secs(2));
}

#[test]
fn the_approval_completes_the_initialisation_and_the_dialog_ends() {
    // [PINTAN B.4.3.4] Schritt 2c (B): HITAN process S, the UPD and the
    // return codes; then the signed dialog end [Formals C.4.2].
    let mut state = synchronised(913);
    let mut entropy = SequenceEntropy::new();
    let pending = open(&mut state, &mut entropy);
    let progress = poll(
        pending,
        vector!("dialogs/decoupled/02-poll.request.fints"),
        vector!("dialogs/decoupled/02-poll.response.fints"),
        &mut state,
        &mut entropy,
    );
    let progress = poll(
        decoupled(challenge(progress)),
        vector!("dialogs/decoupled/03-poll.request.fints"),
        vector!("dialogs/decoupled/03-poll.response.fints"),
        &mut state,
        &mut entropy,
    );
    let executed = done(progress);
    assert_eq!(codes(executed.outcome.expect("approved").feedback()), [10, 20, 3920]);
    assert_eq!(state.user().map(|user| user.version()), Some(3));
    let transmit = built(executed.dialog.end(&credentials(), &mut env(&mut entropy)));
    let reply = done(exchange(
        transmit,
        vector!("dialogs/decoupled/04-end.request.fints"),
        vector!("dialogs/decoupled/04-end.response.fints"),
        &mut state,
        &mut entropy,
    ));
    assert_eq!(codes(reply.feedback()), [100]);
}
