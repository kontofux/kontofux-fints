//! Transactions over a period as typed values: the facade asks for the
//! format the bank offers (camt where both are), follows touchdown points
//! with challenges in between, joins MT940 fragments, reads camt documents
//! page by page, and returns the two-level model with a flat view
//! (ARCHITECTURE §16.1, §21 item 21; GUIDE "In banking terms";
//! [Formals B.6.3], [Messages C.2.1.1.1], [Messages C.2.3.1.1.1], [Messages
//! E.7]).

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::limits::{LimitKind, Limits as AccessLimits};
use kontofux_fints::setup::Setup;
use kontofux_fints_banking::Amount;
use kontofux_fints_banking::statement::{EntryStatus, Format, Limits};
use kontofux_fints_banking::{Date, Error, PendingList, Period, Transactions};
use kontofux_fints_testkit::bank::{MockBalance, MockBank, MockStatement, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::documents::{self, camt_in_two_pages, camt_with_batch, mt940};
use crate::support::flow::{self, finish_counting, logged_in};
use crate::support::{Facade, Flavour, prepared};

/// Logs in at a bank of `scenario` and fetches the transactions of the
/// first account since 1 January, answering every challenge.
fn fetch<F: Flavour>(scenario: Scenario) -> (MockBank, Transactions) {
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let step = bank.transactions(&fixtures::credentials(), &account, Period::since(fixtures::date(1, 1)));
    let (reply, _) = finish_counting(&mut bank, step);
    (mock, reply.into_value())
}

/// The amount in cents, signed (debits negative).
fn cents(money: Option<Amount>) -> Option<i64> {
    money.and_then(|money| money.value.to_minor_units(2))
}

/// The camt schema of the mock bank's statements.
fn camt() -> Option<Format> {
    Some(Format::Iso20022(kontofux_fints_formats::iso20022::Schema::parse(fixtures::CAMT_052).unwrap()))
}

both_facades!(
    mt940_pages_are_joined_and_read,
    camt_is_preferred_where_the_bank_offers_both_formats,
    mt940_is_used_where_the_bank_offers_no_camt,
    camt_is_used_where_the_bank_offers_no_mt940,
    camt_pages_are_documents_of_their_own,
    a_batch_keeps_its_booking_and_its_transactions,
    the_flat_view_has_one_line_per_transaction,
    a_single_booking_has_one_set_of_details,
    what_few_banks_say_in_camt_reaches_the_application,
    what_few_banks_say_in_mt940_reaches_the_application,
    pending_transactions_in_mt942_are_kept_apart,
    pending_transactions_in_camt_are_kept_apart,
    pages_that_need_a_tan_are_answered_and_the_pages_go_on,
    a_challenge_on_a_later_page_keeps_the_pages_before_it,
    a_camt_page_with_several_documents_reads_each_of_them,
    the_request_names_one_camt_version_the_reader_knows,
    no_entries_are_empty_transactions_not_an_error,
    an_old_start_is_kept_within_the_banks_retention_and_the_end_left_open,
    a_named_end_in_the_future_is_asked_for_and_any_other_left_open,
    a_refused_end_in_the_future_is_the_error_of_that_call_alone,
    a_start_moved_by_the_retention_says_so,
    the_banks_warnings_stay_with_the_transactions,
    paging_is_bounded_by_the_access_limits,
    a_statement_beyond_the_facade_limit_is_refused,
    a_statement_that_cannot_be_read_is_a_read_error_and_the_dialog_stays,
);

fn mt940_pages_are_joined_and_read<F: Flavour>() {
    let (mock, transactions) = fetch::<F>(Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(3)));

    let amounts: Vec<_> = transactions.booked().map(|transaction| cents(transaction.amount())).collect();
    assert_eq!(amounts, [Some(-1250), Some(-700), Some(-10_000)], "a record cut between pages is whole again");
    assert_eq!(transactions.format(), Some(Format::Mt940));
    assert_eq!(mock.ledger().submissions(Transaction::StatementMt940), 3, "every touchdown point followed");
}

fn camt_is_preferred_where_the_bank_offers_both_formats<F: Flavour>() {
    let (mock, transactions) = fetch::<F>(Scenario::new().statement(mt940(1)).statement(camt_with_batch()));

    assert_eq!(transactions.format(), camt());
    assert_eq!(mock.ledger().submissions(Transaction::StatementMt940), 0);
}

fn mt940_is_used_where_the_bank_offers_no_camt<F: Flavour>() {
    let scenario =
        Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1)).statement(camt_with_batch());

    let (mock, transactions) = fetch::<F>(scenario);

    assert_eq!(transactions.format(), Some(Format::Mt940));
    assert_eq!(mock.ledger().submissions(Transaction::StatementCamt), 0);
}

fn what_few_banks_say_in_camt_reaches_the_application<F: Flavour>() {
    let pages = vec![fixtures::detailed_camt_document()];
    let statement = MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), pages);

    let (_mock, transactions) = fetch::<F>(Scenario::new().statement(statement));

    assert!(transactions.diagnostics().is_empty(), "{:?}", transactions.diagnostics());
    let report = &transactions.statements()[0];
    assert!(report.period().is_some() && report.summary().is_some() && report.created_at().is_some());
    assert_eq!((report.interest().len(), report.balances()[1].credit_lines().len()), (1, 1));
    let [card, transfer, returned, batch] = report.entries() else { panic!("{report:?}") };
    let details = card.details().unwrap();
    assert_eq!((details.exchange_rates().len(), details.charge_records().len()), (1, 2));
    assert_eq!(details.card().and_then(|card| card.masked_number()), Some("************1111"));
    assert!(details.dates().is_some() && details.references().uetr().is_some());
    assert_eq!(transfer.remittance().structured().len(), 2);
    assert_eq!(returned.details().unwrap().return_details().unwrap().information().len(), 2);
    assert_eq!(batch.charge_records().len(), 1);
}

fn what_few_banks_say_in_mt940_reaches_the_application<F: Flavour>() {
    let pages = vec![fixtures::detailed_mt940_document()];
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), pages);

    let (_mock, transactions) =
        fetch::<F>(Scenario::new().not_offered(Transaction::StatementCamt).statement(statement));

    let entries: Vec<_> = transactions.booked_entries().collect();
    let transfer = entries[0].details().unwrap();
    let payee = transfer.counterparty().unwrap();
    assert!(payee.iban().is_some() && payee.account_number().is_some());
    assert!(transfer.own_party().is_some() && !transfer.other_fields().is_empty());
    let returned = entries[1].details().unwrap();
    assert!(returned.original_amount().is_some() && returned.references().cheque_number().is_some());
}

fn camt_is_used_where_the_bank_offers_no_mt940<F: Flavour>() {
    let scenario = Scenario::new().not_offered(Transaction::StatementMt940).statement(camt_with_batch());

    let (_mock, transactions) = fetch::<F>(scenario);

    assert_eq!(transactions.format(), camt());
    assert_eq!(transactions.booked_entries().count(), 2);
}

fn camt_pages_are_documents_of_their_own<F: Flavour>() {
    // Each page carries complete camt.052 documents [Messages E.7]: joining
    // their bytes would make one malformed document.
    let (mock, transactions) = fetch::<F>(Scenario::new().statement(camt_in_two_pages()));

    let references: Vec<_> = transactions.booked_entries().map(|entry| entry.reference()).collect();
    assert_eq!(references, [Some("TESTKIT-REF-1"), Some("TESTKIT-REF-2"), Some("TESTKIT-REF-3")]);
    assert_eq!(transactions.statements().len(), 2);
    assert_eq!(mock.ledger().submissions(Transaction::StatementCamt), 2);
}

fn a_batch_keeps_its_booking_and_its_transactions<F: Flavour>() {
    let (_mock, transactions) = fetch::<F>(Scenario::new().statement(camt_with_batch()));

    let batch = transactions.booked_entries().nth(1).expect("the batch booking");
    assert_eq!(cents(Some(batch.amount())), Some(-15_000), "the booking's sum");
    assert_eq!(batch.reference(), Some("TESTKIT-REF-2"));
    assert_eq!(batch.batch().and_then(|batch| batch.number_of_transactions()), Some(2));
    let amounts: Vec<_> = batch.transactions().iter().map(|details| cents(details.amount())).collect();
    assert_eq!(amounts, [Some(-10_000), Some(-5_000)]);
}

fn the_flat_view_has_one_line_per_transaction<F: Flavour>() {
    let (_mock, transactions) = fetch::<F>(Scenario::new().statement(camt_with_batch()));

    let lines: Vec<_> = transactions
        .booked()
        .map(|transaction| {
            (cents(transaction.amount()), transaction.references().end_to_end_id(), transaction.entry().reference())
        })
        .collect();
    assert_eq!(
        lines,
        [
            (Some(6_000), Some("E2E-SINGLE"), Some("TESTKIT-REF-1")),
            (Some(-10_000), Some("E2E-BATCH-1"), Some("TESTKIT-REF-2")),
            (Some(-5_000), Some("E2E-BATCH-2"), Some("TESTKIT-REF-2")),
        ]
    );
}

fn a_single_booking_has_one_set_of_details<F: Flavour>() {
    let (_mock, transactions) = fetch::<F>(Scenario::new().statement(camt_with_batch()));

    let single = transactions.booked_entries().next().expect("the single booking");
    assert_eq!(single.transactions().len(), 1);
    assert_eq!(single.counterparty().and_then(|party| party.name()), Some("Max Mustermann"));
    assert_eq!(single.remittance().unstructured(), ["Erstattung"]);
    assert_eq!(single.status(), EntryStatus::Booked);
}

fn pending_transactions_in_mt942_are_kept_apart<F: Flavour>() {
    let statement = mt940(1).pending(documents::mt942_pending());
    let (_mock, transactions) =
        fetch::<F>(Scenario::new().not_offered(Transaction::StatementCamt).statement(statement));

    let pending: Vec<_> = transactions.pending().map(|transaction| cents(transaction.amount())).collect();
    assert_eq!(pending, [Some(-3_500)]);
    assert_eq!(transactions.booked().count(), 3, "booked and pending are not mixed");
    assert!(transactions.pending_entries().all(|entry| entry.status() == EntryStatus::Pending));
}

fn pending_transactions_in_camt_are_kept_apart<F: Flavour>() {
    let statement = camt_with_batch().pending(documents::camt_pending());
    let (_mock, transactions) = fetch::<F>(Scenario::new().statement(statement));

    let pending: Vec<_> = transactions.pending().map(|transaction| transaction.references().end_to_end_id()).collect();
    assert_eq!(pending, [Some("E2E-PENDING")]);
    assert_eq!(transactions.pending_statements().len(), 1);
    assert_eq!(transactions.booked_entries().count(), 2);
}

fn pages_that_need_a_tan_are_answered_and_the_pages_go_on<F: Flavour>() {
    let scenario = Scenario::new()
        .not_offered(Transaction::StatementCamt)
        .statement(mt940(3))
        .sca(Transaction::StatementMt940, Sca::Required);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let step = bank.transactions(&fixtures::credentials(), &account, Period::since(fixtures::date(1, 1)));
    let (reply, challenges) = finish_counting(&mut bank, step);

    assert!(challenges >= 1, "the bank asked for a TAN");
    assert_eq!(reply.value().booked().count(), 3, "no page lost across the challenges");
}

fn a_challenge_on_a_later_page_keeps_the_pages_before_it<F: Flavour>() {
    // The first page comes without a challenge, the second needs a TAN:
    // `resume` must go on with the fragment of page one, whose last record
    // continues on page two [Formals B.6.3].
    let scenario = Scenario::new()
        .not_offered(Transaction::StatementCamt)
        .statement(mt940(3))
        .sca_on_page(Transaction::StatementMt940, 2);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let step = bank.transactions(&fixtures::credentials(), &account, Period::since(fixtures::date(1, 1)));
    let (reply, challenges) = finish_counting(&mut bank, step);

    assert_eq!(challenges, 1);
    let amounts: Vec<_> = reply.value().booked().map(|transaction| cents(transaction.amount())).collect();
    assert_eq!(amounts, [Some(-1250), Some(-700), Some(-10_000)], "nothing of page one was lost");
    assert_eq!(mock.ledger().submissions(Transaction::StatementMt940), 3);
}

fn a_camt_page_with_several_documents_reads_each_of_them<F: Flavour>() {
    // "Gebuchte camt-Umsätze" holds 1..n documents per page
    // [Messages C.2.3.1.1.1].
    let (_mock, transactions) = fetch::<F>(Scenario::new().statement(documents::camt_two_documents_on_one_page()));

    let references: Vec<_> = transactions.booked_entries().map(|entry| entry.reference()).collect();
    assert_eq!(references, [Some("TESTKIT-REF-1"), Some("TESTKIT-REF-2"), Some("TESTKIT-REF-3")]);
    assert_eq!(transactions.statements().len(), 2);
}

fn the_request_names_one_camt_version_the_reader_knows<F: Flavour>() {
    // HKCAZ "Unterstützte camt-messages": the best version the formats
    // crate reads and the bank lists, in the bank's spelling [Messages
    // C.2.3.1.1.1]; exactly one, as banks fail on several.
    let scenario =
        Scenario::new().camt_schemas(vec![fixtures::camt_052_v2(), fixtures::camt_052()]).statement(camt_with_batch());

    let (mock, _transactions) = fetch::<F>(scenario);

    let named = mock.ledger().camt_schemas_named().first().cloned().expect("an HKCAZ");
    assert_eq!(named, [fixtures::camt_052()]);
}

fn an_old_start_is_kept_within_the_banks_retention_and_the_end_left_open<F: Flavour>() {
    // [Messages D] "Speicherzeitraum": an older start is answered partially
    // or refused by banks; an end of today cuts entries a bank dates on
    // the next business day. The reply names the period.
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let old = kontofux_fints::types::Date::new(2000, 1, 1).unwrap();

    let step = bank.transactions(&fixtures::credentials(), &account, Period::since(old));
    let (reply, _) = finish_counting(&mut bank, step);

    let period = reply.value().period();
    assert!(period.from().is_some_and(|from| from > old), "{period:?}");
    assert_eq!(period.to(), None);
    drop(mock);
}

/// Today is 2 January 2026; the 5th is the next bank day.
fn next_bank_day() -> Date {
    fixtures::date(1, 5)
}

fn a_named_end_in_the_future_is_asked_for_and_any_other_left_open<F: Flavour>() {
    // "Bis Datum" is optional [Messages C.2.1.1.1.2, C.2.3.1.1.1]. The mock
    // bank keeps what is dated later for a request that names such an end.
    let (from, to) = (fixtures::date(1, 1), next_bank_day());
    let camt = Scenario::new().statement(camt_with_batch().pending_through(to, documents::camt_pending()));
    let swift = mt940(1).pending_through(to, documents::mt942_pending());
    let swift = Scenario::new().not_offered(Transaction::StatementCamt).statement(swift);
    for scenario in [camt, swift] {
        let (_mock, mut bank) = logged_in::<F>(scenario);
        let account = flow::first_account(&mut bank);
        let mut ask = |period| {
            let step = bank.transactions(&fixtures::credentials(), &account, period);
            finish_counting(&mut bank, step).0.into_value()
        };

        for period in [Period::all(), Period::since(from), Period::between(from, to)] {
            let open = ask(period);
            assert_eq!((open.pending().count(), open.period().to()), (0, None), "{period:?}");
        }
        let early = ask(Period::through(from, fixtures::date(1, 4)));
        assert_eq!((early.pending().count(), early.period().to()), (0, Some(fixtures::date(1, 4))));

        let named = ask(Period::through(from, to));
        assert_eq!((named.pending().count(), named.period()), (1, Period::through(from, to)));
        assert_eq!(named.pending_list(), &PendingList::InStatement);
        assert!(!named.pending_is_complete(), "nothing may be dropped for this answer");
        assert!(named.booked().count() > 0);
    }
}

fn a_refused_end_in_the_future_is_the_error_of_that_call_alone<F: Flavour>() {
    let refused = ReturnCode::new(9210).unwrap();
    let scenario = Scenario::new().reject(Transaction::StatementCamt, refused, "Zeitraum liegt in der Zukunft.");
    let booked = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(10_000), fixtures::date(1, 2));
    let scenario = scenario.balance(booked);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();

    let period = Period::through(fixtures::date(1, 1), next_bank_day());
    let error = bank.transactions(&credentials, &account, period).unwrap_err();

    assert!(error.feedback().is_some_and(|feedback| feedback.contains(refused)), "{error:?}");
    assert!(bank.is_logged_in());
    let _ = flow::done(bank.balance(&credentials, &account));
}

fn a_start_moved_by_the_retention_says_so<F: Flavour>() {
    // A shortened history must not pass for the one asked
    // for; an open start asks for what the bank keeps.
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let old = kontofux_fints::types::Date::new(2000, 1, 1).unwrap();

    let step = bank.transactions(&fixtures::credentials(), &account, Period::since(old));
    let (moved, _) = finish_counting(&mut bank, step);
    let step = bank.transactions(&fixtures::credentials(), &account, Period::all());
    let (open, _) = finish_counting(&mut bank, step);

    assert!(moved.value().shortened());
    assert!(!open.value().shortened());
}

fn no_entries_are_empty_transactions_not_an_error<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let step = bank.transactions(&fixtures::credentials(), &account, Period::all());
    let (reply, _) = finish_counting(&mut bank, step);

    assert_eq!((reply.value().statements(), reply.value().pending_statements()), (&[][..], &[][..]));
    assert!(reply.feedback().contains(ReturnCode::NO_ENTRIES));
    drop(mock);
}

fn the_banks_warnings_stay_with_the_transactions<F: Flavour>() {
    let warning = ReturnCode::new(3997).unwrap();
    let scenario =
        Scenario::new().statement(camt_in_two_pages()).warning(warning, "Umsätze älter als 90 Tage nur mit TAN");
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let step = bank.transactions(&fixtures::credentials(), &account, Period::all());
    let (reply, _) = finish_counting(&mut bank, step);

    assert_eq!(reply.feedback().find(warning).map(|kept| kept.text()), Some("Umsätze älter als 90 Tage nur mit TAN"));
}

fn paging_is_bounded_by_the_access_limits<F: Flavour>() {
    let mock = MockBank::new(Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(3)));
    let mut limits = AccessLimits::default();
    limits = limits.with_max_pages(2);
    let setup = Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .limits(limits)
        .build()
        .unwrap();
    let mut bank = F::built(setup, &mock, prepared(&mock), Limits::default());
    flow::login(&mut bank);
    let account = flow::first_account(&mut bank);

    let error = bank.transactions(&fixtures::credentials(), &account, Period::all()).unwrap_err();

    assert!(matches!(&error, Error::Limit(limit) if limit.kind() == LimitKind::Pages), "{error:?}");
    assert_eq!(mock.ledger().submissions(Transaction::StatementMt940), 2, "nothing beyond the bound is sent");
}

fn a_statement_beyond_the_facade_limit_is_refused<F: Flavour>() {
    let mock = kontofux_fints_testkit::bank::MockBank::new(
        Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(3)),
    );
    let mut limits = Limits::default();
    limits.max_len = fixtures::statement_document().len() - 1;
    let mut bank = F::built(mock.setup(), &mock, prepared(&mock), limits);
    flow::login(&mut bank);
    let account = flow::first_account(&mut bank);

    let step = bank.transactions(&fixtures::credentials(), &account, Period::all());
    let error = match step {
        Err(error) => error,
        Ok(step) => flow::finish(&mut bank, step).unwrap_err(),
    };

    assert!(matches!(error, Error::Limit(_)), "{error:?}");
    drop(mock);
}

fn a_statement_that_cannot_be_read_is_a_read_error_and_the_dialog_stays<F: Flavour>() {
    let garbage = MockStatement::mt940(fixtures::iban(fixtures::IBAN), vec![b"<html>Wartung</html>".to_vec()]);
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().not_offered(Transaction::StatementCamt).statement(garbage));
    let account = flow::first_account(&mut bank);

    let error = bank.transactions(&fixtures::credentials(), &account, Period::all()).unwrap_err();

    assert!(matches!(error, Error::Statement(_)), "{error:?}");
    assert!(bank.is_logged_in(), "a document the facade cannot read does not end the dialog");
}
