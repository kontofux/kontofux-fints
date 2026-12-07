//! Interrupting a call with a cancel token (`kontofux_fints::cancel`):
//! nothing is sent once the token is cancelled, and an order whose request
//! may have left before the cancellation is in doubt, never "not sent".

use kontofux_fints::Error;
use kontofux_fints::cancel::CancelToken;
use kontofux_fints::error::DoubtReason;
use kontofux_fints::op::Accounts;
use kontofux_fints::transport::{Delivery, Kind};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, done, messages, transfer};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_cancelled_token_stops_the_call_before_anything_is_sent,
    an_order_cancelled_before_it_left_is_not_executed,
    an_order_cancelled_in_flight_is_in_doubt,
    a_new_token_lets_the_access_go_on,
);

/// A bank of `scenario`, a store, and an access loaded from it, set up and
/// logged in, holding a clone of the returned token.
fn session<F: Flavour>(scenario: Scenario) -> (MockBank, CancelToken, F::Access<MemoryStore>) {
    let bank = MockBank::new(scenario);
    let mut access = F::load(bank.setup(), &bank, MemoryStore::new()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    let token = CancelToken::new();
    access.set_cancel_token(token.clone());
    (bank, token, access)
}

fn exempt() -> Scenario {
    Scenario::new().sca(Transaction::CreditTransfer, kontofux_fints_testkit::bank::Sca::Exempt)
}

fn assert_cancelled_before_sending(error: &Error) {
    match error {
        Error::Transport(error) => assert_eq!((error.kind(), error.delivery()), (Kind::Cancelled, Delivery::NotSent)),
        other => panic!("expected a cancelled transport, got {other:?}"),
    }
}

fn a_cancelled_token_stops_the_call_before_anything_is_sent<F: Flavour>() {
    let (bank, token, mut access) = session::<F>(Scenario::new());
    let sent = messages(&bank);

    token.cancel();
    let error = access.execute(&fixtures::credentials(), Accounts::all()).unwrap_err();

    assert_cancelled_before_sending(&error);
    assert_eq!(messages(&bank), sent, "nothing reached the bank");
}

fn an_order_cancelled_before_it_left_is_not_executed<F: Flavour>() {
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::Cancelled(Delivery::NotSent));
    let (bank, _token, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    assert_cancelled_before_sending(&error);
    assert!(access.orders_in_doubt().is_empty(), "{:?}", access.orders_in_doubt());
    assert!(bank.ledger().executed().is_empty(), "the bank executed nothing");
}

fn an_order_cancelled_in_flight_is_in_doubt<F: Flavour>() {
    let scenario = exempt().fault(At::Transaction(Transaction::CreditTransfer), Fault::Cancelled(Delivery::Unknown));
    let (_bank, _token, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected an order in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::Interrupted);
    assert_eq!(access.orders_in_doubt().len(), 1, "recorded before the request left");
    assert_eq!(access.orders_in_doubt()[0].reference(), Some(&fixtures::order_ref(1)));
}

fn a_new_token_lets_the_access_go_on<F: Flavour>() {
    let (bank, token, mut access) = session::<F>(Scenario::new());
    token.cancel();
    assert!(access.execute(&fixtures::credentials(), Accounts::all()).is_err());

    access.set_cancel_token(CancelToken::new());
    let accounts = done(access.execute(&fixtures::credentials(), Accounts::all()));

    assert!(!accounts.value().is_empty());
    assert!(messages(&bank) > 0);
}
