//! Every failure is a typed error that says what it did to the dialog and
//! keeps the bank's return codes (ARCHITECTURE §15.2, §12.2, §12.1).

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::{DialogFate, NotOffered, ProtocolError};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::limits::{LimitKind, Limits};
use kontofux_fints::op::{Accounts, Balance};
use kontofux_fints::sca::Credentials;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::Pin;
use kontofux_fints_testkit::bank::{At, Fault, MockBank, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, session, transfer};
use crate::support::{Driver, Flavour};

/// A balance request that the bank's answer `fault` spoils: the error, and
/// whether the session is closed afterwards.
fn spoiled_balance<F: Flavour>(fault: Fault) -> (Error, bool) {
    let scenario = Scenario::new().fault(At::Transaction(Transaction::Balance), fault);
    let (_bank, mut access) = session::<F>(scenario);
    let error = access.execute(&fixtures::credentials(), Balance::of(fixtures::account())).unwrap_err();
    (error, access.dialog_state() == DialogState::Closed)
}

both_drivers!(
    a_declined_order_keeps_every_return_code_and_the_session,
    a_wrong_message_number_closes_the_dialog,
    an_answer_of_another_dialog_closes_the_dialog,
    a_truncated_answer_is_a_wire_error,
    an_answer_that_is_no_message_is_a_wire_error,
    an_oversized_answer_is_refused_by_the_limit,
    a_dialog_the_bank_aborted_is_reported_with_its_codes,
    a_request_that_never_left_is_retryable_and_costs_nothing,
    a_lost_answer_to_a_read_request_is_not_an_order_in_doubt,
    a_transaction_the_bank_does_not_offer_is_unsupported,
    a_pin_the_bank_cannot_receive_is_refused_without_revealing_it,
);

fn a_declined_order_keeps_every_return_code_and_the_session<F: Flavour>() {
    let code = ReturnCode::new(9010).unwrap();
    let text = "Auftrag abgelehnt: Empfängerkonto gesperrt";
    let (bank, mut access) = session::<F>(Scenario::new().reject(Transaction::CreditTransfer, code, text));
    let credentials = fixtures::credentials();

    let error = flow::run(&mut access, transfer(1)).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("expected a rejection, got {error:?}") };
    assert_eq!(rejection.feedback().find(code).map(|feedback| feedback.text()), Some(text));
    assert_eq!(error.feedback().map(|feedback| feedback.contains(code)), Some(true));
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert!(bank.ledger().executed().is_empty());
    done(access.execute(&credentials, Accounts::all()));
}

fn a_wrong_message_number_closes_the_dialog<F: Flavour>() {
    let (error, closed) = spoiled_balance::<F>(Fault::WrongMessageNumber);

    assert!(matches!(error, Error::Protocol(ProtocolError::MessageNumber { .. })), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert!(closed);
}

fn an_answer_of_another_dialog_closes_the_dialog<F: Flavour>() {
    let (error, closed) = spoiled_balance::<F>(Fault::WrongDialogId);

    assert!(matches!(error, Error::Protocol(ProtocolError::DialogMismatch)), "{error:?}");
    assert!(closed);
}

fn a_truncated_answer_is_a_wire_error<F: Flavour>() {
    let (error, closed) = spoiled_balance::<F>(Fault::Truncated);

    assert!(matches!(error, Error::Protocol(ProtocolError::Unreadable(_))), "{error:?}");
    assert!(closed);
}

fn an_answer_that_is_no_message_is_a_wire_error<F: Flavour>() {
    let (error, closed) = spoiled_balance::<F>(Fault::Garbage);

    assert!(matches!(error, Error::Protocol(ProtocolError::Unreadable(_))), "{error:?}");
    assert!(closed);
}

fn an_oversized_answer_is_refused_by_the_limit<F: Flavour>() {
    let bank =
        MockBank::new(Scenario::new().fault(At::Transaction(Transaction::Balance), Fault::Oversized(128 * 1024)));
    let mut limits = Limits::default();
    limits = limits.with_max_message_len(64 * 1024);
    let setup = Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .limits(limits)
        .build()
        .unwrap();
    let mut access = F::build(setup, &bank, AccessState::new());
    flow::set_up(&mut access);
    flow::login(&mut access);

    let error = access.execute(&fixtures::credentials(), Balance::of(fixtures::account())).unwrap_err();

    assert!(matches!(&error, Error::Limit(limit) if limit.kind() == LimitKind::MessageLen), "{error:?}");
    assert!(access.dialog_state() == DialogState::Closed);
}

fn a_dialog_the_bank_aborted_is_reported_with_its_codes<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    bank.expire_dialogs();

    let error = access.execute(&fixtures::credentials(), Accounts::all()).unwrap_err();

    let Error::Protocol(ProtocolError::Aborted(feedback)) = &error else { panic!("expected an abort, got {error:?}") };
    assert!(feedback.contains(ReturnCode::DIALOG_ABORTED));
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert!(access.dialog_state() == DialogState::Closed);
}

fn a_request_that_never_left_is_retryable_and_costs_nothing<F: Flavour>() {
    let scenario =
        Scenario::new().fault(At::Transaction(Transaction::Balance), Fault::ConnectionLost(Delivery::NotSent));
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let sent = flow::messages(&bank);

    let error = access.execute(&credentials, Balance::of(fixtures::account())).unwrap_err();

    let Error::Transport(transport) = &error else { panic!("expected a transport error, got {error:?}") };
    assert_eq!(transport.delivery(), Delivery::NotSent);
    assert!(error.is_retryable());
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent);
    assert!(access.dialog_state() == DialogState::Open);
    // The same call again: the message number was not consumed, which the
    // bank checks.
    done(access.execute(&credentials, Accounts::all()));
}

fn a_lost_answer_to_a_read_request_is_not_an_order_in_doubt<F: Flavour>() {
    let scenario =
        Scenario::new().fault(At::Transaction(Transaction::Balance), Fault::ConnectionLost(Delivery::Unknown));
    let (_bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), Balance::of(fixtures::account())).unwrap_err();

    assert!(matches!(error, Error::Transport(_)), "no order, so not `Indeterminate`: {error:?}");
    assert_eq!(error.dialog(), DialogFate::Unknown);
    assert!(!error.is_retryable());
    assert!(access.dialog_state() == DialogState::Closed);
    assert!(access.orders_in_doubt().is_empty());
}

fn a_transaction_the_bank_does_not_offer_is_unsupported<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().not_offered(Transaction::Balance));
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), Balance::of(fixtures::account())).unwrap_err();

    let expected = Transaction::Balance.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::Transaction { segment }) if *segment == expected),
        "{error:?}"
    );
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent);
}

/// Every rendering of an error and of its sources: `Display`, `Debug`, and
/// the `Display` of each `source()`.
fn renderings(error: &Error) -> Vec<String> {
    let mut texts = vec![error.to_string(), format!("{error:?}")];
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        texts.push(cause.to_string());
        texts.push(format!("{cause:?}"));
        source = cause.source();
    }
    texts
}

fn a_pin_the_bank_cannot_receive_is_refused_without_revealing_it<F: Flavour>() {
    // A PIN is `an` in ISO 8859-1 [PINTAN D "Benutzerdefinierte Signatur",
    // Formals B.1]: a character outside it cannot be sent. The error names
    // the field, never the PIN or any of its characters (ARCHITECTURE §15.1).
    let bank = MockBank::new(Scenario::new());
    let mut access = flow::ready::<F>(&bank);
    let sent = flow::messages(&bank);
    let pin = "71\u{20ac}3x";
    let credentials = Credentials::from(Pin::new(pin.to_owned()));

    let error = access.open(&credentials).map(drop).unwrap_err();

    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent, "nothing was sent");
    for text in renderings(&error) {
        assert!(!text.contains('\u{20ac}') && !text.contains(pin), "{text}");
    }
}
