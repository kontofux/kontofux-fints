//! The application side of the flows, written once: answering challenges
//! the way `docs/GUIDE.md` does, and getting an access to the point a test
//! starts from.

use kontofux_fints::Error;
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{CreditTransfer, Operation};
use kontofux_fints::sca::{Challenge, DecoupledChallenge, PayeeChallenge, PayeeStatus, Resume, Step, TanChallenge};
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::fixtures;

use super::{Driver, Flavour};

/// The answer an attentive user gives: the right TAN, a poll for an
/// approval, a poll for a payee result still being computed, and a
/// confirmation of any other payee result.
pub fn answer<O: Operation>(challenge: Challenge<O>) -> Resume<O> {
    match challenge {
        Challenge::Tan(challenge) => challenge.answer(fixtures::tan()),
        Challenge::Decoupled(challenge) => challenge.poll(),
        Challenge::Payee(challenge) if matches!(challenge.check().status(), PayeeStatus::Pending { .. }) => {
            challenge.poll()
        }
        Challenge::Payee(challenge) => challenge.confirm(),
        other => other.cancel(),
    }
}

/// Answers challenges until the call is done (GUIDE, "Challenges":
/// `authorise`): an operation, a login, or a call with a dialog of its own,
/// whose dialog the access then ends by itself.
pub fn complete<D: Driver, O: Operation>(
    access: &mut D,
    mut step: Step<Reply<O::Output>, O>,
) -> Result<Reply<O::Output>, Error> {
    let credentials = fixtures::credentials();
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = access.resume(&credentials, answer(challenge))?,
        }
    }
}

/// Executes `op` in the open dialog and answers its challenges.
pub fn run<D: Driver, O: Operation>(access: &mut D, op: O) -> Result<Reply<O::Output>, Error> {
    let step = access.execute(&fixtures::credentials(), op)?;
    complete(access, step)
}

/// Answers the challenges of a call until it is done (ARCHITECTURE §18.1:
/// `finish`).
pub fn finish<D: Driver, O: Operation>(access: &mut D, challenge: Challenge<O>) -> Result<Reply<O::Output>, Error> {
    complete(access, Step::Challenge(challenge))
}

/// Opens the dialog of the access, answering a login challenge (GUIDE:
/// `login`).
pub fn login<D: Driver>(access: &mut D) -> Reply<()> {
    let step = access.open(&fixtures::credentials()).expect("open");
    complete(access, step).expect("log in")
}

/// A new access of the bank's user without state.
pub fn fresh<F: Flavour>(bank: &MockBank) -> F::Access<MemoryStore> {
    F::build(bank.setup(), bank, AccessState::new())
}

/// An access that is set up: synchronised, a TAN method and, where needed,
/// a TAN medium chosen (GUIDE, "Setup").
pub fn ready<F: Flavour>(bank: &MockBank) -> F::Access<MemoryStore> {
    let mut access = fresh::<F>(bank);
    set_up(&mut access);
    access
}

/// Synchronises `access` and makes the choices of a first-time setup: the
/// first TAN method if none was selected, the first active medium if one
/// is required.
pub fn set_up<D: Driver>(access: &mut D) {
    let credentials = fixtures::credentials();
    match access.synchronize(&credentials).expect("synchronize") {
        Step::Done(_) => {}
        Step::Challenge(challenge) => drop(finish(access, challenge).expect("synchronize with a challenge")),
    }
    if access.state().selected_tan_method().is_none() {
        let method = access.state().tan_methods().first().expect("a TAN method").id();
        access.select_tan_method(method).expect("select the TAN method");
    }
    if access.state().tan_medium_required() {
        let media = match access.list_tan_media(&credentials).expect("list TAN media") {
            Step::Done(reply) => reply.into_value(),
            Step::Challenge(challenge) => finish(access, challenge).expect("TAN media with a challenge").into_value(),
        };
        let medium = media.iter().find(|medium| medium.is_active()).expect("an active TAN medium");
        access.select_tan_medium(medium.name().clone()).expect("select the TAN medium");
    }
}

/// A mock bank of `scenario` and an access that is set up and logged in.
pub fn session<F: Flavour>(scenario: Scenario) -> (MockBank, F::Access<MemoryStore>) {
    let bank = MockBank::new(scenario);
    let mut access = ready::<F>(&bank);
    login(&mut access);
    (bank, access)
}

/// The test transfer of 12.50 EUR to the test payee, with reference
/// `order-<n>`.
pub fn transfer(n: u32) -> CreditTransfer {
    CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, &format!("E2E-{n}")))
        .with_reference(fixtures::order_ref(n))
}

/// The number of messages the bank has received so far.
pub fn messages(bank: &MockBank) -> usize {
    bank.ledger().messages().len()
}

/// The challenge of a step that must be one.
pub fn challenge<T, O: Operation>(step: Result<Step<T, O>, Error>) -> Challenge<O> {
    match step {
        Ok(Step::Challenge(challenge)) => challenge,
        Ok(Step::Done(_)) => panic!("expected a challenge, the call is done"),
        Err(error) => panic!("expected a challenge, got {error:?}"),
    }
}

/// The value of a step that must be done.
pub fn done<T, O: Operation>(step: Result<Step<T, O>, Error>) -> T {
    match step {
        Ok(Step::Done(done)) => done,
        Ok(Step::Challenge(challenge)) => panic!("expected the call to be done, got {challenge:?}"),
        Err(error) => panic!("expected the call to be done, got {error:?}"),
    }
}

/// The TAN challenge of a step that must be one.
pub fn tan<T, O: Operation>(step: Result<Step<T, O>, Error>) -> TanChallenge<O> {
    match challenge(step) {
        Challenge::Tan(challenge) => challenge,
        other => panic!("expected a TAN challenge, got {other:?}"),
    }
}

/// The decoupled challenge of a step that must be one.
pub fn decoupled<T, O: Operation>(step: Result<Step<T, O>, Error>) -> DecoupledChallenge<O> {
    match challenge(step) {
        Challenge::Decoupled(challenge) => challenge,
        other => panic!("expected a decoupled challenge, got {other:?}"),
    }
}

/// The payee challenge of a step that must be one.
pub fn payee<T, O: Operation>(step: Result<Step<T, O>, Error>) -> PayeeChallenge<O> {
    match challenge(step) {
        Challenge::Payee(challenge) => challenge,
        other => panic!("expected a payee challenge, got {other:?}"),
    }
}
