//! Errors keep everything: the protocol library's error passes through as
//! `Error::Bank` with the bank's return codes, an order in doubt stays
//! `InDoubt` and is in the store under the application's reference,
//! and an answer that never left the machine can be given again
//! (ARCHITECTURE §15.2, §16.1; GUIDE "An order in doubt").

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::transport::Delivery;
use kontofux_fints_banking::{Error, Period, Speed, Transfer};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, logged_in, login, messages, tan};
use crate::support::{Facade, Flavour, prepared};

fn transfer(n: u32) -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250))
        .reference(fixtures::order_ref(n))
}

both_facades!(
    a_rejection_keeps_the_banks_code_and_text,
    a_wrong_pin_is_the_banks_answer_unchanged,
    a_lost_answer_after_authorising_is_indeterminate,
    an_order_in_doubt_is_recorded_under_the_applications_reference,
    after_an_indeterminate_order_the_dialog_is_gone_and_nothing_more_is_sent,
    an_answer_that_never_left_comes_back_as_the_same_challenge,
);

fn a_rejection_keeps_the_banks_code_and_text<F: Flavour>() {
    let refused = ReturnCode::new(9210).unwrap();
    let scenario =
        Scenario::new().reject(Transaction::StatementCamt, refused, "Bereichende darf nicht vor Bereichanfang liegen");
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let error = bank.transactions(&fixtures::credentials(), &account, Period::all()).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("{error:?}") };
    let kept = rejection.feedback().find(refused).expect("the bank's code");
    assert_eq!(kept.text(), "Bereichende darf nicht vor Bereichanfang liegen");
    assert!(bank.is_logged_in(), "a declined request leaves the dialog open [Formals B.7.5]");
}

fn a_wrong_pin_is_the_banks_answer_unchanged<F: Flavour>() {
    let mock = MockBank::new(Scenario::new());
    let mut bank = F::bank(&mock, prepared(&mock));

    let error = bank.login(&fixtures::wrong_credentials()).unwrap_err();

    assert!(matches!(error, Error::WrongPin(_)), "{error:?}");
    let codes = error.feedback().map(|feedback| feedback.contains(ReturnCode::new(9942).unwrap()));
    assert_eq!(codes, Some(true), "{error:?}");
    assert!(!bank.is_logged_in());
}

fn a_lost_answer_after_authorising_is_indeterminate<F: Flavour>() {
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    let (mock, mut bank) = logged_in::<F>(Scenario::new().fault(At::Authorisation, lost));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let challenge = tan(flow::transfer(&mut bank, &account, &transfer(1), Speed::Standard));

    let error = bank.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(error.order_fate(), kontofux_fints_banking::OrderFate::InDoubt);
    assert_eq!(mock.ledger().executed().len(), 1, "the bank did execute it: only the answer was lost");
}

fn an_order_in_doubt_is_recorded_under_the_applications_reference<F: Flavour>() {
    let mock = MockBank::new(Scenario::new().fault(At::Authorisation, Fault::ConnectionLost(Delivery::Unknown)));
    let mut bank = F::stored(&mock, prepared(&mock), MemoryStore::new()).unwrap();
    login(&mut bank);
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let challenge = tan(flow::transfer(&mut bank, &account, &transfer(7), Speed::Standard));

    let _ = bank.resume(&credentials, challenge.answer(fixtures::tan()));

    let references: Vec<_> = bank.orders_in_doubt().iter().map(|intent| intent.reference().cloned()).collect();
    assert_eq!(references, [Some(fixtures::order_ref(7))]);
    // The user checked the account: the order leaves the record.
    let id = bank.orders_in_doubt()[0].id();
    assert!(bank.resolve(id).unwrap());
    assert!(bank.orders_in_doubt().is_empty());
}

fn after_an_indeterminate_order_the_dialog_is_gone_and_nothing_more_is_sent<F: Flavour>() {
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    let (mock, mut bank) = logged_in::<F>(Scenario::new().fault(At::Authorisation, lost));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let challenge = tan(flow::transfer(&mut bank, &account, &transfer(1), Speed::Standard));
    let _ = bank.resume(&credentials, challenge.answer(fixtures::tan()));
    let sent = messages(&mock);

    let again = flow::transfer(&mut bank, &account, &transfer(2), Speed::Standard);

    assert!(!bank.is_logged_in());
    assert!(matches!(again, Err(Error::NotLoggedIn)), "{again:?}");
    assert_eq!(messages(&mock), sent);
}

fn an_answer_that_never_left_comes_back_as_the_same_challenge<F: Flavour>() {
    let unsent = Fault::ConnectionLost(Delivery::NotSent);
    let (mock, mut bank) = logged_in::<F>(Scenario::new().fault(At::Authorisation, unsent));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let challenge = tan(flow::transfer(&mut bank, &account, &transfer(1), Speed::Standard));

    let again = flow::challenge(bank.resume(&credentials, challenge.answer(fixtures::tan())));
    assert!(again.not_sent().is_some(), "the reason it was not sent");
    let receipt = bank.resume(&credentials, flow::answer(again));

    assert!(matches!(receipt, Ok(kontofux_fints_banking::Step::Done(_))), "{receipt:?}");
    assert_eq!(mock.ledger().executed().len(), 1, "executed once");
}
