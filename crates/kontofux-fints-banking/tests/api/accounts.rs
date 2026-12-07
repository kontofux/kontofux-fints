//! Accounts and balances, passed through from the protocol library with
//! every return code; a challenge for either is continued with `resume`
//! (README; GUIDE "In banking terms"; [Messages C.10.1], [Messages C.2.1.2]).

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::Balance;
use kontofux_fints::sca::Challenge;
use kontofux_fints_testkit::bank::{MockAccount, MockBalance, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, challenge, done, finish, logged_in};
use crate::support::{Facade, Flavour};

both_facades!(
    accounts_are_the_users_sepa_accounts,
    a_balance_has_booked_pending_and_available_amounts,
    the_banks_warnings_stay_with_the_balance,
    a_balance_that_needs_a_tan_is_continued_with_resume,
    an_accounts_request_that_needs_a_tan_is_continued_with_resume,
);

fn balance() -> MockBalance {
    MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(123_456), fixtures::date(1, 2))
        .pending(fixtures::euros(100_000))
        .credit_line(fixtures::euros(50_000))
        .available(fixtures::euros(150_000))
}

fn accounts_are_the_users_sepa_accounts<F: Flavour>() {
    let accounts = vec![
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).product_name("Girokonto"),
        MockAccount::new(fixtures::iban(fixtures::SECOND_IBAN), fixtures::HOLDER),
    ];
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().accounts(accounts));

    let accounts = done(bank.accounts(&fixtures::credentials())).into_value();

    let ibans: Vec<_> =
        accounts.iter().filter_map(|account| account.reference().iban()).map(|iban| iban.as_str()).collect();
    assert_eq!(ibans, [fixtures::IBAN, fixtures::SECOND_IBAN]);
    assert_eq!(accounts[0].holder(), fixtures::HOLDER);
    assert_eq!(accounts[0].product_name(), Some("Girokonto"));
}

fn a_balance_has_booked_pending_and_available_amounts<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance()));
    let account = flow::first_account(&mut bank);

    let balances = done(bank.balance(&fixtures::credentials(), &account)).into_value();

    assert_eq!(
        (balances.booked().amount(), balances.booked().date()),
        (fixtures::euros(123_456), fixtures::date(1, 2))
    );
    assert_eq!(balances.pending().map(|entry| entry.amount()), Some(fixtures::euros(100_000)));
    assert_eq!(balances.credit_line(), Some(fixtures::euros(50_000)));
    assert_eq!(balances.available(), Some(fixtures::euros(150_000)));
}

fn the_banks_warnings_stay_with_the_balance<F: Flavour>() {
    let warning = ReturnCode::new(3997).unwrap();
    let scenario = Scenario::new().balance(balance()).warning(warning, "Hinweis: Wartungsarbeiten am Sonntag");
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let reply = done(bank.balance(&fixtures::credentials(), &account));

    assert_eq!(reply.feedback().find(warning).map(|kept| kept.text()), Some("Hinweis: Wartungsarbeiten am Sonntag"));
}

fn a_balance_that_needs_a_tan_is_continued_with_resume<F: Flavour>() {
    let scenario = Scenario::new().balance(balance()).sca(Transaction::Balance, Sca::Required);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let first: Challenge<Balance> = challenge(bank.balance(&fixtures::credentials(), &account));
    let reply = finish(&mut bank, kontofux_fints_banking::Step::Challenge(first)).unwrap();

    assert_eq!(reply.value().booked().amount(), fixtures::euros(123_456));
}

fn an_accounts_request_that_needs_a_tan_is_continued_with_resume<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().sca(Transaction::Accounts, Sca::Required));

    let step = bank.accounts(&fixtures::credentials()).unwrap();
    let accounts = finish(&mut bank, step).unwrap().into_value();

    assert_eq!(accounts.len(), 1);
}
