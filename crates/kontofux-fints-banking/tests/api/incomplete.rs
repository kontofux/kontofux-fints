//! A result that is not all the bank holds is an error by default, with
//! what was read inside (docs/API.md §3.3), and booked means
//! booked.

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::SegmentId;
use kontofux_fints_banking::ops::Accounts;
use kontofux_fints_banking::{Account, Error, Gap, Period, Transactions};
use kontofux_fints_testkit::bank::{At, MockAccount, MockStatement, Reshape, Scenario, Target, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::documents::vector;
use crate::support::flow::{self, done, logged_in};
use crate::support::{Facade, Flavour};

both_facades!(
    accounts_the_library_cannot_read_make_the_list_incomplete,
    a_cut_without_a_continuation_point_is_incomplete,
    a_statement_with_an_unreadable_entry_is_incomplete_with_the_rest_inside,
    a_statement_whose_balances_disagree_is_incomplete_with_the_rest_inside,
    the_part_of_the_answer_decides_booked_or_pending,
    booked_holds_only_booked_entries_whatever_document_they_came_in,
    a_raw_execute_leaves_the_judgement_to_the_application,
);

fn two_accounts(edits: impl IntoIterator<Item = Reshape>) -> Scenario {
    let accounts = vec![
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER),
        MockAccount::new(fixtures::iban(fixtures::SECOND_IBAN), fixtures::HOLDER),
    ];
    Scenario::new().accounts(accounts).reshape(At::Transaction(Transaction::Accounts), edits)
}

/// The second account's `ktz` with a "Kontoverwendung SEPA" that is no
/// `jn`: the library cannot read it.
fn broken_second_account() -> Reshape {
    let second = format!("J:{}", fixtures::SECOND_IBAN);
    Reshape::Bytes {
        segment: SegmentId::from_static("HISPA"),
        find: second.clone().into_bytes(),
        replace: format!("X{}", &second[1..]).into_bytes(),
    }
}

fn accounts_the_library_cannot_read_make_the_list_incomplete<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(two_accounts([broken_second_account()]));

    let error = bank.accounts(&fixtures::credentials()).unwrap_err();

    let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
    assert_eq!(incomplete.gaps(), [Gap::EntriesLeftOut { count: 1 }]);
    let partial = incomplete.into_partial::<Vec<Account>>().expect("the accounts read");
    assert_eq!(partial.value().len(), 1, "the readable account is inside");
}

fn a_cut_without_a_continuation_point_is_incomplete<F: Flavour>() {
    let cut = Reshape::add(Target::Segment(SegmentId::from_static("HKSPA")), ReturnCode::TOUCHDOWN);
    let (_mock, mut bank) = logged_in::<F>(two_accounts([cut]));

    let error = bank.accounts(&fixtures::credentials()).unwrap_err();

    assert!(matches!(&error, Error::Incomplete(i) if i.gaps() == [Gap::CutWithoutContinuation]), "{error:?}");
}

fn a_statement_with_an_unreadable_entry_is_incomplete_with_the_rest_inside<F: Flavour>() {
    // An amount that is no amount; the statement's entries no longer
    // add up to its balances.
    let document = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
        :61:2611171117D0,50NTRFNONREF\r\n:61:2611171117DX,YZNTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), vec![document.to_vec()]);
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let error = bank.transactions(&fixtures::credentials(), &account, Period::all()).unwrap_err();

    let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
    assert_eq!(incomplete.gaps(), [Gap::UnreadableEntries { count: 1 }]);
    let partial = incomplete.partial::<Transactions>().expect("what was read");
    assert_eq!(partial.value().booked().count(), 1);
    assert!(bank.is_logged_in());
}

fn a_statement_whose_balances_disagree_is_incomplete_with_the_rest_inside<F: Flavour>() {
    // Opening balance plus the booked entries is not the
    // closing balance [SWIFT MT940 :60F:, :61:, :62F:]: an entry is missing
    // or misread. That is no clean, complete result.
    let document = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
        :61:2611171117D0,50NTRFNONREF\r\n:62F:C261118EUR0,40\r\n-";
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), vec![document.to_vec()]);
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let error = bank.transactions(&fixtures::credentials(), &account, Period::all()).unwrap_err();

    let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
    assert_eq!(incomplete.gaps(), [Gap::Inconsistent { count: 1 }]);
    assert_eq!(incomplete.partial::<Transactions>().expect("what was read").value().booked().count(), 1);
}

fn the_part_of_the_answer_decides_booked_or_pending<F: Flavour>() {
    // [Messages C.2.1.1.1] "gebuchte Umsätze" are an MT940: a booked
    // document with an interim report's :13D: keeps its entries booked;
    // the reader alone would take them as pending.
    let booked = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:13D:2611181200+0100\r\n\
        :60F:C261117EUR1,00\r\n:61:2611171117D0,50NTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), vec![booked.to_vec()]);
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let transactions = done(bank.transactions(&fixtures::credentials(), &account, Period::all())).into_value();

    assert_eq!(transactions.booked().count(), 1);
    assert_eq!(transactions.pending().count(), 0);
}

fn booked_holds_only_booked_entries_whatever_document_they_came_in<F: Flavour>() {
    let statement = MockStatement::camt(
        fixtures::iban(fixtures::IBAN),
        fixtures::camt_052(),
        vec![vector("camt/booked_mixed.xml")],
    );
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().statement(statement));
    let account = flow::first_account(&mut bank);

    let transactions = done(bank.transactions(&fixtures::credentials(), &account, Period::all())).into_value();

    let cents = |line: kontofux_fints_banking::statement::Transaction<'_>| {
        line.amount().and_then(|amount| amount.value.to_minor_units(2))
    };
    assert_eq!(transactions.booked().map(cents).collect::<Vec<_>>(), [Some(-2000)]);
    assert_eq!(transactions.pending().map(cents).collect::<Vec<_>>(), [Some(-3000)]);
    assert_eq!(transactions.information().map(cents).collect::<Vec<_>>(), [Some(4000)]);
    assert_eq!(transactions.future().map(cents).collect::<Vec<_>>(), [Some(5000)]);
    assert_eq!(transactions.booked_entries().count(), 1);
}

fn a_raw_execute_leaves_the_judgement_to_the_application<F: Flavour>() {
    // The pass-through returns the protocol library's reply as it is, with
    // the diagnostic that says it is incomplete.
    let (_mock, mut bank) = logged_in::<F>(two_accounts([broken_second_account()]));

    let reply = done(bank.execute(&fixtures::credentials(), Accounts::all()));

    assert_eq!(reply.value().len(), 1);
    assert!(!reply.diagnostics().is_empty());
}
