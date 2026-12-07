//! Cancelling a challenge abandons the order by not authorising it: nothing
//! is sent, `Error::Cancelled` is reported and the session stays usable
//! (ARCHITECTURE §10.1, §12.2; GUIDE "Three rules worth knowing").

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::DialogFate;
use kontofux_fints::op::Accounts;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Sca, Scenario};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, done, session, transfer};
use crate::support::{Driver, Flavour};

/// Cancels the challenge of the test transfer in `scenario` and checks the
/// promise: nothing sent, nothing executed, session usable. Returns the
/// error of the cancelled call.
fn cancel_in<F: Flavour>(scenario: Scenario) -> Error {
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let challenge = flow::challenge(access.execute(&credentials, transfer(1)));
    let sent = flow::messages(&bank);

    let error = access.resume(&credentials, challenge.cancel()).unwrap_err();

    assert_eq!(flow::messages(&bank), sent, "cancelling sends nothing");
    assert!(bank.ledger().executed().is_empty());
    assert!(access.dialog_state() == DialogState::Open);
    done(access.execute(&credentials, Accounts::all()));
    error
}

both_drivers!(
    a_cancelled_tan_challenge_sends_nothing_and_keeps_the_session,
    a_cancelled_approval_sends_nothing_and_keeps_the_session,
    a_cancelled_login_challenge_ends_its_dialog,
    a_cancelled_challenge_leaves_nothing_in_the_store,
);

fn a_cancelled_tan_challenge_sends_nothing_and_keeps_the_session<F: Flavour>() {
    let error = cancel_in::<F>(Scenario::new());

    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
}

fn a_cancelled_approval_sends_nothing_and_keeps_the_session<F: Flavour>() {
    // The user may have approved on the other device [PINTAN B.4.2.2]: the
    // order is in doubt, and the error says so.
    let error =
        cancel_in::<F>(Scenario::new().tan_method(MockTanMethod::decoupled(fixtures::decoupled_method(), "App")));

    let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), kontofux_fints::error::DoubtReason::ChallengeDropped);
    // The dialog is kept, and the error says so: an application
    // that logged in again would be told `Busy`.
    assert_eq!(error.dialog(), DialogFate::Alive);
}

fn a_cancelled_login_challenge_ends_its_dialog<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().login_sca(Sca::Required));
    let mut access = flow::ready::<F>(&bank);
    let credentials = fixtures::credentials();
    let challenge = flow::challenge(access.open(&credentials));
    let ended = bank.ledger().dialogs_ended();

    let error = access.resume(&credentials, challenge.cancel()).unwrap_err();

    assert!(matches!(error, Error::Cancelled), "{error:?}");
    // Without a session to return the dialog to, the driver ends it instead
    // of leaving it to time out (ARCHITECTURE §12.2).
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    // And the access is free for the next dialog.
    flow::login(&mut access);
}

fn a_cancelled_challenge_leaves_nothing_in_the_store<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    let credentials = fixtures::credentials();
    let challenge = flow::challenge(access.execute(&credentials, transfer(1)));
    assert!(access.pending_challenge().is_some());

    access.resume(&credentials, challenge.cancel()).unwrap_err();

    assert!(access.pending_challenge().is_none());
    assert!(access.orders_in_doubt().is_empty());
    let restarted = F::load(bank.setup(), &bank, store).unwrap();
    assert!(restarted.pending_challenge().is_none(), "the store was written before the call returned");
}
