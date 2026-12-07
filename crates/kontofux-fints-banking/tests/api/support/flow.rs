//! The application side of the flows, written once: answering challenges
//! the way `docs/GUIDE.md` does, and getting a facade to the point a test
//! starts from.

use kontofux_fints::op::Operation;
use kontofux_fints::sca::{Challenge, DecoupledChallenge, PayeeChallenge, PayeeStatus, Resume, TanChallenge};
use kontofux_fints::store::MemoryStore;
use kontofux_fints_banking::ops::{BatchDirectDebit, CreditTransfer, DirectDebit as DebitOrder};
use kontofux_fints_banking::{
    Account, DebitCollection, DirectDebit, Error, OrderReceipt, Reply, Request, Speed, Step, Transfer,
};
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::fixtures;

use super::{Facade, Flavour, prepared};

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

/// GUIDE "In banking terms", `finish`: answers challenges until the
/// request is done.
pub fn finish<B: Facade, O: Request>(
    bank: &mut B,
    mut step: Step<Reply<O::Value>, O>,
) -> Result<Reply<O::Value>, Error> {
    let credentials = fixtures::credentials();
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = bank.resume(&credentials, answer(challenge))?,
        }
    }
}

/// Like [`finish`], counting the challenges on the way.
pub fn finish_counting<B: Facade, O: Request>(
    bank: &mut B,
    step: Result<Step<Reply<O::Value>, O>, Error>,
) -> (Reply<O::Value>, usize) {
    let credentials = fixtures::credentials();
    let (mut step, mut challenges) = (step.expect("the request"), 0);
    loop {
        match step {
            Step::Done(reply) => return (reply, challenges),
            Step::Challenge(challenge) => {
                challenges += 1;
                step = bank.resume(&credentials, answer(challenge)).expect("resume");
            }
        }
    }
}

/// GUIDE "In banking terms": the login loop.
pub fn login<B: Facade>(bank: &mut B) -> Reply<()> {
    let credentials = fixtures::credentials();
    let mut step = bank.login(&credentials).expect("login");
    loop {
        match step {
            Step::Done(reply) => return reply,
            Step::Challenge(challenge) => step = bank.resume(&credentials, answer(challenge)).expect("resume login"),
        }
    }
}

/// A facade over an access to a new mock bank of `scenario` that is set up
/// but not logged in.
pub fn ready<F: Flavour>(scenario: Scenario) -> (MockBank, F::Bank<MemoryStore>) {
    let mock = MockBank::new(scenario);
    let bank = F::bank(&mock, prepared(&mock));
    (mock, bank)
}

/// As [`ready`], logged in.
pub fn logged_in<F: Flavour>(scenario: Scenario) -> (MockBank, F::Bank<MemoryStore>) {
    let (mock, mut bank) = ready::<F>(scenario);
    login(&mut bank);
    (mock, bank)
}

/// The user's account with `iban`, as the facade lists it.
pub fn account<B: Facade>(bank: &mut B, iban: &str) -> Account {
    let step = bank.accounts(&fixtures::credentials());
    let accounts = finish(bank, step.expect("accounts")).expect("accounts").into_value();
    accounts
        .into_iter()
        .find(|account| account.reference().iban().is_some_and(|own| own.as_str() == iban))
        .expect("the account")
}

/// The user's first account ([`fixtures::IBAN`]).
pub fn first_account<B: Facade>(bank: &mut B) -> Account {
    account(bank, fixtures::IBAN)
}

/// The number of messages the bank has received so far.
pub fn messages(mock: &MockBank) -> usize {
    mock.ledger().messages().len()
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

/// GUIDE "Paying": prepares `transfer` from `account` and submits it.
pub fn transfer<B: Facade>(
    bank: &mut B,
    account: &Account,
    transfer: &Transfer,
    speed: Speed,
) -> Result<Step<Reply<OrderReceipt>, CreditTransfer>, Error> {
    let order = bank.prepare_transfer(account, transfer, speed)?;
    bank.submit(&fixtures::credentials(), order)
}

/// A transfer that is prepared, submitted and answered like an attentive
/// user does: its receipt.
pub fn transferred<B: Facade>(bank: &mut B, account: &Account, transfer: &Transfer) -> Reply<OrderReceipt> {
    let step = self::transfer(bank, account, transfer, Speed::Standard).expect("submit");
    finish(bank, step).expect("the receipt")
}

/// GUIDE "Paying": prepares a direct debit and submits it.
pub fn debit<B: Facade>(
    bank: &mut B,
    account: &Account,
    collection: &DebitCollection,
    debit: &DirectDebit,
) -> Result<Step<Reply<OrderReceipt>, DebitOrder>, Error> {
    let order = bank.prepare_debit(account, collection, debit)?;
    bank.submit(&fixtures::credentials(), order)
}

/// Prepares a batch of direct debits and submits it.
pub fn debits<B: Facade>(
    bank: &mut B,
    account: &Account,
    collection: &DebitCollection,
    debits: &[DirectDebit],
) -> Result<Step<Reply<OrderReceipt>, BatchDirectDebit>, Error> {
    let order = bank.prepare_debits(account, collection, debits)?;
    bank.submit(&fixtures::credentials(), order)
}
