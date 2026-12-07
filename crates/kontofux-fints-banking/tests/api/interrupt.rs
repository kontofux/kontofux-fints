//! Interrupting a facade call with a cancel token: nothing is sent once the
//! token is cancelled, and an order whose request may have left is in
//! doubt, never "not sent" (`kontofux_fints::cancel`).

use kontofux_fints::transport::{Delivery, Kind};
use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::{CancelToken, DoubtReason, Error, OrderFate, Speed, Transfer};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, Sca, Scenario, Transaction};
use kontofux_fints_testkit::env::FixedClock;
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, logged_in, messages};
use crate::support::{Facade, Flavour, prepared};

fn transfer() -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250))
        .reference(fixtures::order_ref(1))
}

fn exempt() -> Scenario {
    Scenario::new().sca(Transaction::CreditTransfer, Sca::Exempt)
}

both_facades!(
    a_cancelled_token_sends_no_order,
    an_order_cancelled_in_flight_is_in_doubt,
    a_new_token_lets_the_bank_go_on,
);

fn a_cancelled_token_sends_no_order<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(exempt());
    let account = flow::first_account(&mut bank);
    let token = CancelToken::new();
    bank.set_cancel_token(token.clone());
    let sent = messages(&mock);

    token.cancel();
    let error = flow::transfer(&mut bank, &account, &transfer(), Speed::Standard).unwrap_err();

    let Error::Transport(failure) = &error else { panic!("{error:?}") };
    assert_eq!((failure.kind(), failure.delivery()), (Kind::Cancelled, Delivery::NotSent));
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert_eq!(messages(&mock), sent, "nothing reached the bank");
    assert!(bank.orders_in_doubt().is_empty());
}

fn an_order_cancelled_in_flight_is_in_doubt<F: Flavour>() {
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::Cancelled(Delivery::Unknown));
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let error = flow::transfer(&mut bank, &account, &transfer(), Speed::Standard).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("{error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::Interrupted);
    assert_eq!(error.order_fate(), OrderFate::InDoubt);
    assert_eq!(bank.orders_in_doubt().len(), 1);
}

fn a_new_token_lets_the_bank_go_on<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let token = CancelToken::new();
    bank.set_cancel_token(token.clone());
    token.cancel();
    assert!(bank.accounts(&fixtures::credentials()).is_err());

    bank.set_cancel_token(CancelToken::new());

    assert!(!flow::done(bank.accounts(&fixtures::credentials())).value().is_empty());
}

#[test]
fn the_builder_takes_the_token() {
    let mock = MockBank::new(Scenario::new());
    let token = CancelToken::new();
    let mut bank = Bank::builder(mock.setup(), mock.clone())
        .clock(FixedClock::default())
        .state(&prepared(&mock).to_bytes())
        .unwrap()
        .cancel_token(token.clone())
        .build();
    let sent = messages(&mock);
    token.cancel();

    let error = bank.login(&fixtures::credentials()).unwrap_err();

    assert!(matches!(&error, Error::Transport(failure) if failure.kind() == Kind::Cancelled), "{error:?}");
    assert!(bank.cancel_token().is_cancelled());
    assert_eq!(messages(&mock), sent, "nothing reached the bank");
}
