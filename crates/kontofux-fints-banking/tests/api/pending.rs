//! The transactions a bank has not booked yet, from the statement's answer
//! or from its own list (`HKVMK` [Messages C.2.1.1.5]): they reach the
//! application once, whichever way they come; what goes wrong with the
//! list never costs the transactions; and no TAN is asked for by surprise.

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::limits::Limits as AccessLimits;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::SegmentId;
use kontofux_fints_banking::statement::{DiagnosticKind, EntryStatus, Limits};
use kontofux_fints_banking::{
    Amount, DialogFate, Error, Gap, NotOffered, PendingFailure, PendingList, Period, Remedy, Step, Transactions,
};
use kontofux_fints_testkit::bank::{
    At, Fault, MockAccount, MockBank, MockPendingItems, MockStatement, Reshape, Sca, Scenario, Target, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::documents::{self, camt_with_batch, mt940, vector};
use crate::support::flow::{self, done, finish_counting, logged_in};
use crate::support::{Facade, Flavour, prepared};

const VMK: Transaction = Transaction::PendingTransactions;

/// The list of the first account in one document per page.
fn listed(pages: Vec<Vec<u8>>) -> MockPendingItems {
    MockPendingItems::new(fixtures::iban(fixtures::IBAN), pages)
}

/// The two items of the fixtures (35.00 debit, 20.00 credit), the document
/// cut into `pages` pages anywhere.
fn items(pages: usize) -> MockPendingItems {
    let document = fixtures::pending_items_document();
    let len = document.len().div_ceil(pages);
    listed(document.chunks(len).map(<[u8]>::to_vec).collect())
}

/// A bank whose statement (three bookings) carries no pending transactions,
/// and whose own list has two.
fn separate() -> Scenario {
    Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1)).pending_items(items(1))
}

/// Fetches the transactions of the first account with the list, without a
/// challenge.
fn fetch<F: Flavour>(scenario: Scenario) -> (MockBank, F::Bank<kontofux_fints::store::MemoryStore>, Transactions) {
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let step = bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all());
    let transactions = done(step).into_value();
    (mock, bank, transactions)
}

/// The pending amounts in cents, signed.
fn pending(transactions: &Transactions) -> Vec<Option<i64>> {
    transactions.pending().map(|line| line.amount().and_then(|money| money.value.to_minor_units(2))).collect()
}

/// The failure of a list that did not come.
fn failure(transactions: &Transactions) -> &PendingFailure {
    match transactions.pending_list() {
        PendingList::Failed(failure) => failure,
        other => panic!("{other:?}"),
    }
}

/// The transactions are those of the statement, and nothing pending.
fn assert_statement_kept(transactions: &Transactions) {
    assert_eq!(transactions.booked().count(), 3, "the transactions read are all there");
    assert!(transactions.pending_statements().is_empty() && !transactions.pending_is_complete());
}

/// An MT942 without entries: the bank's word that there are none.
const NO_ENTRIES: &[u8] =
    b"\r\n:20:TESTKIT-942\r\n:25:00000000/0532013000\r\n:28C:0\r\n:34F:EUR0,\r\n:13D:2601021000+0100\r\n-";

both_facades!(
    the_banks_own_list_reaches_the_application,
    a_list_in_pages_is_whole_again,
    transactions_alone_never_asks_for_the_list,
    a_pending_document_of_the_statement_wins,
    a_pending_document_without_entries_does_not_suppress_the_list,
    the_banks_none_stands_where_the_list_cannot_be_asked_for,
    the_banks_none_stands_where_it_refuses_the_list,
    a_list_that_failed_is_said_also_where_the_statement_named_none,
    entries_for_information_stay_beside_the_list,
    documents_joined_without_a_line_end_keep_their_currency,
    a_pending_entry_in_a_booked_document_wins_too,
    a_pending_camt_entry_without_a_usable_status_is_pending,
    a_booked_camt_entry_without_a_usable_status_is_as_before,
    a_field_without_a_document_says_nothing,
    an_empty_pending_document_for_a_past_period_says_nothing_about_now,
    pending_transactions_of_a_statement_with_gaps_are_not_complete,
    a_bank_without_items_says_so,
    a_bank_without_the_list_gives_what_transactions_gives,
    an_account_without_the_right_is_not_asked_for,
    a_list_that_may_need_a_tan_is_left_out_and_can_be_asked_for,
    a_tan_demanded_against_hipins_is_not_triggered,
    a_bank_with_the_pin_alone_gives_its_list,
    a_challenge_of_the_statement_goes_on_to_the_list,
    a_refused_list_keeps_the_transactions,
    a_refused_pin_with_the_list_says_so,
    a_lost_or_broken_answer_keeps_the_transactions,
    a_call_cancelled_during_the_list_keeps_the_transactions,
    a_list_that_cannot_be_read_keeps_the_transactions,
    a_list_that_fails_on_a_later_page_gives_none_of_it,
    a_list_beyond_the_bounds_keeps_the_transactions,
    a_list_with_an_unreadable_entry_is_incomplete_and_no_error,
    a_list_cut_without_continuation_is_incomplete_and_no_error,
    gaps_of_the_statement_are_still_an_error_with_the_list_inside,
    items_marked_as_booked_and_in_another_currency_are_pending_as_sent,
    the_list_alone,
    the_list_alone_reports_its_gaps_as_an_error,
    the_list_alone_is_refused_where_it_is_not_offered,
);

fn the_banks_own_list_reaches_the_application<F: Flavour>() {
    let (mock, _bank, transactions) = fetch::<F>(separate());

    assert_eq!(transactions.pending_list(), &PendingList::Listed);
    assert_eq!(pending(&transactions), [Some(-3500), Some(2000)]);
    assert!(transactions.pending_entries().all(|entry| entry.status() == EntryStatus::Pending));
    assert_eq!((transactions.booked().count(), transactions.statements().len()), (3, 1), "nothing is mixed");
    assert!(transactions.pending_feedback().contains(ReturnCode::new(20).unwrap()));
    assert_eq!(mock.ledger().submissions(VMK), 1);
}

fn a_list_in_pages_is_whole_again<F: Flavour>() {
    let scenario = Scenario::new().statement(camt_with_batch()).pending_items(items(4));

    let (mock, _bank, transactions) = fetch::<F>(scenario);

    assert_eq!((pending(&transactions).len(), transactions.pending_is_complete()), (2, true));
    assert_eq!(mock.ledger().submissions(VMK), 4);
}

fn transactions_alone_never_asks_for_the_list<F: Flavour>() {
    // An application that does not ask for it gets what it got before.
    let (mock, mut bank) = logged_in::<F>(separate());
    let account = flow::first_account(&mut bank);

    let transactions = done(bank.transactions(&fixtures::credentials(), &account, Period::all())).into_value();

    assert_eq!(mock.ledger().submissions(VMK), 0);
    assert_eq!(transactions.pending_list(), &PendingList::NotRequested);
    assert_statement_kept(&transactions);
}

fn a_pending_document_of_the_statement_wins<F: Flavour>() {
    // Both sources name the same item: it must not be there twice.
    let list = || listed(vec![documents::mt942_pending()]);
    let swift = mt940(1).pending(documents::mt942_pending());
    let swift = Scenario::new().not_offered(Transaction::StatementCamt).statement(swift);
    let camt = Scenario::new().statement(camt_with_batch().pending(documents::camt_pending()));
    for scenario in [swift, camt] {
        let (mock, _bank, transactions) = fetch::<F>(scenario.pending_items(list()));

        assert_eq!(pending(&transactions), [Some(-3500)]);
        assert_eq!(transactions.pending_list(), &PendingList::InStatement);
        assert_eq!(mock.ledger().submissions(VMK), 0);
    }
}

/// A bank whose statement says in a pending document that there are none,
/// and whose list has two.
fn says_none() -> Scenario {
    let statement = mt940(1).pending(NO_ENTRIES.to_vec());
    Scenario::new().not_offered(Transaction::StatementCamt).statement(statement).pending_items(items(1))
}

fn a_pending_document_without_entries_does_not_suppress_the_list<F: Flavour>() {
    // A bank may send the document always and name them in its list only.
    let (mock, _bank, transactions) = fetch::<F>(says_none());

    assert_eq!((pending(&transactions).len(), transactions.pending_list()), (2, &PendingList::Listed));
    assert!(transactions.pending_is_complete());
    assert_eq!(mock.ledger().submissions(VMK), 1);
}

fn the_banks_none_stands_where_the_list_cannot_be_asked_for<F: Flavour>() {
    // Such a bank answers so every time: an application that kept what it
    // has would keep it for ever.
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(VMK);
    let banks = [
        says_none().not_offered(VMK),
        says_none().accounts(vec![account]),
        says_none().sca(VMK, Sca::Required),
        says_none().sca(VMK, Sca::Required).hipins_without_tan(VMK),
    ];
    for scenario in banks {
        let (_mock, _bank, transactions) = fetch::<F>(scenario);

        assert_eq!((pending(&transactions), transactions.pending_list()), (vec![], &PendingList::InStatement));
        assert!(transactions.pending_is_complete());
    }
}

fn the_banks_none_stands_where_it_refuses_the_list<F: Flavour>() {
    // The bank offers the list and refuses it for this account, every time.
    for code in [9210, 9010] {
        let code = ReturnCode::new(code).unwrap();
        let (_mock, bank, transactions) = fetch::<F>(says_none().reject(VMK, code, "Abgelehnt"));

        assert_eq!((pending(&transactions), transactions.pending_list()), (vec![], &PendingList::InStatement));
        assert!(transactions.pending_is_complete() && transactions.pending_feedback().contains(code));
        assert!(bank.is_logged_in());
        // A statement that said nothing leaves nothing that could stand.
        let (_mock, _bank, transactions) = fetch::<F>(separate().reject(VMK, code, "Abgelehnt"));
        failure(&transactions);
        assert!(!transactions.pending_is_complete() && transactions.pending_feedback().contains(code));
    }
}

fn a_list_that_failed_is_said_also_where_the_statement_named_none<F: Flavour>() {
    let code = |code| ReturnCode::new(code).unwrap();
    let fault = |fault| says_none().fault(At::Transaction(VMK), fault);
    let omitted = [Reshape::Omit(SegmentId::from_static("HIVMK"))];
    let banks = [
        // The refusal ended the dialog.
        (fault(Fault::Refused(code(9010))), DialogFate::Closed),
        // It is about the login: signature, PIN, a lock, the TAN method.
        (says_none().reject(VMK, code(9340), "Signatur fehlerhaft"), DialogFate::Closed),
        (says_none().reject(VMK, code(9942), "PIN ungültig"), DialogFate::Closed),
        (says_none().reject(VMK, code(9931), "Teilnehmersperre"), DialogFate::Closed),
        (says_none().reject(VMK, code(9955), "TAN-Verfahren nicht zugelassen"), DialogFate::Alive),
        // Lost or unreadable.
        (fault(Fault::ConnectionLost(Delivery::Unknown)), DialogFate::Unknown),
        (fault(Fault::ConnectionLost(Delivery::NotSent)), DialogFate::Alive),
        (says_none().reshape(At::Transaction(VMK), omitted), DialogFate::Closed),
    ];
    for (scenario, dialog) in banks {
        let (_mock, _bank, transactions) = fetch::<F>(scenario);

        assert_eq!(failure(&transactions).dialog(), dialog, "{:?}", failure(&transactions));
        assert!(!transactions.pending_is_complete());
        assert_eq!(transactions.booked().count(), 3);
    }
}

fn entries_for_information_stay_beside_the_list<F: Flavour>() {
    // They are not pending: the list is asked for, and nothing the
    // statement said is lost.
    let scenario = camt_bank("08", camt("08", &[Some("BOOK")]), camt("08", &[Some("INFO"), Some("FUTR")]));

    let (mock, _bank, transactions) = fetch::<F>(scenario);

    assert_eq!((pending(&transactions).len(), transactions.pending_list()), (2, &PendingList::Listed));
    assert_eq!((transactions.information().count(), transactions.future().count()), (1, 1));
    assert_eq!((transactions.pending_statements().len(), mock.ledger().submissions(VMK)), (2, 1));
}

fn documents_joined_without_a_line_end_keep_their_currency<F: Flavour>() {
    // [DK 8.1] rule 6: a document begins with CR LF. Where a bank leaves it
    // out, the second one must not become a part of the first, with its
    // currency: after a change of the account's currency the answer holds
    // both. No sums (`:90a:`), which would have shown it.
    let interim = |currency: &str, amount: &str| {
        format!(
            ":20:VMK{currency}\r\n:25:00000000/0532013000\r\n:28C:0\r\n:34F:{currency}0,\r\n\
             :13D:2601021000+0100\r\n:61:2601030103D{amount}NTRFNONREF\r\n:86:116?20Bis {currency}\r\n-"
        )
        .into_bytes()
    };
    let (euros, dollars) = (interim("EUR", "35,00"), interim("USD", "12,00"));
    let expected = [(Some(-3500), "EUR".to_owned()), (Some(-1200), "USD".to_owned())];
    let amounts = |lines: Vec<Option<Amount>>| -> Vec<_> {
        let amounts = lines.into_iter().flatten();
        amounts.map(|money| (money.value.to_minor_units(2), money.currency.as_str().to_owned())).collect()
    };
    let iban = || fixtures::iban(fixtures::IBAN);
    let joined = [euros.clone(), dollars.clone()].concat();
    let in_one_answer = MockPendingItems::segments(iban(), vec![vec![euros.clone(), dollars.clone()]]);
    let lists = [in_one_answer, listed(vec![euros.clone(), dollars.clone()]), listed(vec![joined.clone()])];
    for list in lists {
        let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));
        let (_mock, _bank, transactions) = fetch::<F>(scenario.pending_items(list));

        assert_eq!(amounts(transactions.pending().map(|line| line.amount()).collect()), expected);
        assert_eq!(transactions.pending_statements().len(), 2);
    }

    // The same in both parts of the statement's answer, across its pages.
    let day = |currency: &str, amount: &str, closing: &str| {
        format!(
            ":20:KAZ{currency}\r\n:25:00000000/0532013000\r\n:28C:0\r\n:60F:C260101{currency}100,00\r\n\
             :61:2601020102D{amount}NTRFNONREF\r\n:86:116?20Bis {currency}\r\n:62F:C260102{currency}{closing}\r\n-"
        )
        .into_bytes()
    };
    let pages = vec![day("EUR", "35,00", "65,00"), day("USD", "12,00", "88,00")];
    let statement = MockStatement::mt940(iban(), pages).pending(joined);
    let (_mock, _bank, transactions) =
        fetch::<F>(Scenario::new().not_offered(Transaction::StatementCamt).statement(statement));
    assert_eq!(amounts(transactions.booked().map(|line| line.amount()).collect()), expected);
    assert_eq!(amounts(transactions.pending().map(|line| line.amount()).collect()), expected);
}

fn a_pending_entry_in_a_booked_document_wins_too<F: Flavour>() {
    // A camt document of the booked part may announce pending entries.
    let pages = vec![vector("camt/booked_mixed.xml")];
    let statement = MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), pages);

    let (mock, _bank, transactions) = fetch::<F>(Scenario::new().statement(statement).pending_items(items(1)));

    assert_eq!((pending(&transactions), transactions.pending_list()), (vec![Some(-3000)], &PendingList::InStatement));
    assert_eq!(mock.ledger().submissions(VMK), 0);
}

/// A camt.052 of `version` (02 or 08) with one debit for each of `statuses`
/// (1.00, 2.00, …): the code, or `None` for an entry without `Sts`.
fn camt(version: &str, statuses: &[Option<&str>]) -> Vec<u8> {
    let entry = |(index, code): (usize, &Option<&str>)| {
        let status = match code {
            None => String::new(),
            Some(code) if version == "02" => format!("<Sts>{code}</Sts>"),
            Some(code) => format!("<Sts><Cd>{code}</Cd></Sts>"),
        };
        let amount = index + 1;
        format!("<Ntry><Amt Ccy=\"EUR\">{amount}.00</Amt><CdtDbtInd>DBIT</CdtDbtInd>{status}</Ntry>")
    };
    let entries: String = statuses.iter().enumerate().map(entry).collect();
    format!(
        "<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.052.001.{version}\"><BkToCstmrAcctRpt>\
         <Rpt><Id>R</Id>{entries}</Rpt></BkToCstmrAcctRpt></Document>"
    )
    .into_bytes()
}

/// Missing, empty, unknown, for information, for a future date. ([`camt`]
/// writes codes; a status of the bank's own is tested with the reader.)
const ODD_STATUSES: [Option<&str>; 5] = [None, Some(""), Some("XXXX"), Some("INFO"), Some("FUTR")];

/// A bank that delivers `booked` and `pending` in camt.052 of `version`, and
/// has a list of its own.
fn camt_bank(version: &str, booked: Vec<u8>, pending: Vec<u8>) -> Scenario {
    let schema = if version == "02" { fixtures::camt_052_v2() } else { fixtures::camt_052() };
    let statement = MockStatement::camt(fixtures::iban(fixtures::IBAN), schema.clone(), vec![booked]).pending(pending);
    Scenario::new().camt_schemas(vec![schema]).statement(statement).pending_items(items(1))
}

fn a_pending_camt_entry_without_a_usable_status_is_pending<F: Flavour>() {
    // The part of the answer says "not booked": what the bank forgot to
    // say, or says in a code nobody knows, must reach the user. No error:
    // the document deviates, nothing is missing.
    for version in ["02", "08"] {
        let scenario = camt_bank(version, camt(version, &[Some("BOOK")]), camt(version, &ODD_STATUSES));

        let (mock, _bank, transactions) = fetch::<F>(scenario);

        assert_eq!(pending(&transactions), [Some(-100), Some(-200), Some(-300)], "{version}");
        assert_eq!((transactions.information().count(), transactions.future().count()), (1, 1));
        assert_eq!((transactions.booked().count(), transactions.pending_list()), (1, &PendingList::InStatement));
        let kinds: Vec<_> = transactions.diagnostics().iter().map(|diagnostic| diagnostic.kind).collect();
        use DiagnosticKind::{MissingField, StatusFromSlot, UnknownCode};
        assert_eq!(kinds, [MissingField, MissingField, UnknownCode, StatusFromSlot], "{version}");
        assert_eq!(mock.ledger().submissions(VMK), 0, "the same ones could be in the list");
    }
}

fn a_booked_camt_entry_without_a_usable_status_is_as_before<F: Flavour>() {
    for version in ["02", "08"] {
        let scenario = camt_bank(version, camt(version, &ODD_STATUSES), camt(version, &[Some("PDNG")]));

        let (_mock, _bank, transactions) = fetch::<F>(scenario);

        assert_eq!((transactions.booked().count(), pending(&transactions)), (2, vec![Some(-100)]), "{version}");
        assert_eq!((transactions.information().count(), transactions.future().count()), (2, 1));
    }
}

fn a_field_without_a_document_says_nothing<F: Flavour>() {
    // "Nicht gebuchte Umsätze" sent with nothing in it is no MT942 that
    // says there are none: the list decides.
    for nothing in [&b""[..], b"\r\n", b"\r\n-"] {
        let statement = mt940(1).pending(nothing.to_vec());
        let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement);

        let (_mock, _bank, transactions) = fetch::<F>(scenario.pending_items(items(1)));

        assert_eq!((pending(&transactions).len(), transactions.pending_list()), (2, &PendingList::Listed));
    }
}

fn an_empty_pending_document_for_a_past_period_says_nothing_about_now<F: Flavour>() {
    // [Messages D "Nicht gebuchte Umsätze"] they cannot occur where the
    // period lies in the past.
    let statement = mt940(1).pending(NO_ENTRIES.to_vec());
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement);
    let (_mock, mut bank) = logged_in::<F>(scenario.pending_items(items(1)));
    let account = flow::first_account(&mut bank);
    let past = Period::between(fixtures::date(1, 1), fixtures::date(1, 1));

    let plain = done(bank.transactions(&fixtures::credentials(), &account, past));
    let with = done(bank.transactions_with_pending(&fixtures::credentials(), &account, past));

    assert_eq!(plain.value().pending_list(), &PendingList::NotRequested);
    assert_eq!((pending(with.value()).len(), with.value().pending_list()), (2, &PendingList::Listed));
    // Nor may an entry be dropped: its booking is not in this statement.
    assert!(!plain.value().pending_is_complete() && !with.value().pending_is_complete());

    // A period with a named end that is not past is not in the past.
    let named = Period::through(fixtures::date(1, 1), fixtures::date(1, 2));
    let named = done(bank.transactions(&fixtures::credentials(), &account, named));
    assert_eq!(named.value().pending_list(), &PendingList::InStatement);
}

fn pending_transactions_of_a_statement_with_gaps_are_not_complete<F: Flavour>() {
    // An entry of the pending document that cannot be read; and the answer
    // cut without a way to go on, as Sparkassen do beyond 100 pending
    // entries. The call is an error as before; what is inside must not pass
    // for all there are, and the list, which may name the same ones, is not
    // asked for.
    let cut = Reshape::add(Target::Segment(SegmentId::from_static("HKKAZ")), ReturnCode::TOUCHDOWN);
    let bank_with = |pending: Vec<u8>| {
        let statement = mt940(1).pending(pending);
        Scenario::new().not_offered(Transaction::StatementCamt).statement(statement).pending_items(items(1))
    };
    let cases = [
        (bank_with(WITH_GAP.to_vec()), Gap::UnreadableEntries { count: 1 }),
        (
            bank_with(documents::mt942_pending()).reshape(At::Transaction(Transaction::StatementMt940), [cut]),
            Gap::CutWithoutContinuation,
        ),
    ];
    for (scenario, gap) in cases {
        let (mock, mut bank) = logged_in::<F>(scenario);
        let account = flow::first_account(&mut bank);

        let error = bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()).unwrap_err();

        let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
        assert_eq!(incomplete.gaps(), std::slice::from_ref(&gap));
        let partial = incomplete.into_partial::<Transactions>().unwrap().into_value();
        assert_eq!(partial.pending_list(), &PendingList::Incomplete { gaps: vec![gap] });
        assert_eq!(pending(&partial), [Some(-3500)]);
        assert_eq!(mock.ledger().submissions(VMK), 0);
    }
}

fn a_bank_without_items_says_so<F: Flavour>() {
    // 3010 "Es liegen keine Einträge vor": asked, none there. Different
    // from every state in which the application does not know.
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));

    let (mock, _bank, transactions) = fetch::<F>(scenario);

    assert_eq!((pending(&transactions), transactions.pending_list()), (vec![], &PendingList::Listed));
    assert!(transactions.pending_is_complete());
    assert!(transactions.pending_feedback().contains(ReturnCode::NO_ENTRIES));
    assert_eq!(mock.ledger().submissions(VMK), 1);
}

fn a_bank_without_the_list_gives_what_transactions_gives<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(separate().not_offered(VMK));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();

    let plain = done(bank.transactions(&credentials, &account, Period::all()));
    let with = done(bank.transactions_with_pending(&credentials, &account, Period::all()));

    assert_eq!(with.value().pending_list(), &PendingList::NotOffered);
    assert_statement_kept(with.value());
    assert_eq!(with.value().statements(), plain.value().statements());
    assert_eq!((with.feedback(), with.diagnostics()), (plain.feedback(), plain.diagnostics()));
    assert_eq!(mock.ledger().submissions(VMK), 0);
    assert!(mock.ledger().sent("HKVMK").is_empty(), "nothing more was sent");
}

fn an_account_without_the_right_is_not_asked_for<F: Flavour>() {
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(VMK);

    let (mock, _bank, transactions) = fetch::<F>(separate().accounts(vec![account]));

    assert_eq!(transactions.pending_list(), &PendingList::NotPermitted);
    assert_statement_kept(&transactions);
    assert!(mock.ledger().sent("HKVMK").is_empty());
}

fn a_list_that_may_need_a_tan_is_left_out_and_can_be_asked_for<F: Flavour>() {
    let (mock, mut bank, transactions) = fetch::<F>(separate().sca(VMK, Sca::Required));

    assert_eq!(transactions.pending_list(), &PendingList::TanRequired);
    assert_statement_kept(&transactions);
    assert!(mock.ledger().sent("HKVMK").is_empty(), "nothing the bank could ask a TAN for");

    // The application decides to ask, with the user there.
    let account = flow::first_account(&mut bank);
    let step = bank.pending_transactions(&fixtures::credentials(), &account);
    assert!(matches!(step, Ok(Step::Challenge(_))));
    let (reply, challenges) = finish_counting(&mut bank, step);
    assert_eq!((challenges, pending(reply.value()).len()), (1, 2));
}

fn a_tan_demanded_against_hipins_is_not_triggered<F: Flavour>() {
    // HIPINS exempts HKVMK, the bank answers 9075: with HKTAN the user's
    // phone would ask for an approval nobody expects.
    let scenario = separate().sca(VMK, Sca::Required).hipins_without_tan(VMK);

    let (mock, mut bank, transactions) = fetch::<F>(scenario);

    assert_eq!(transactions.pending_list(), &PendingList::TanRequired);
    assert!(transactions.pending_feedback().contains(ReturnCode::SCA_MISSING));
    assert_statement_kept(&transactions);
    assert!(bank.is_logged_in());
    let account = flow::first_account(&mut bank);
    let again = done(bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()));
    assert_eq!(again.value().pending_list(), &PendingList::TanRequired);
    assert_eq!(mock.ledger().submissions(VMK), 1, "learned: not asked again");
}

fn a_bank_with_the_pin_alone_gives_its_list<F: Flavour>() {
    // Without HKTAN in any message the bank cannot ask for a TAN.
    let mock = MockBank::new(separate().without_strong_authentication());
    let mut bank = F::bank(&mock, AccessState::new());
    done(bank.synchronize(&fixtures::credentials()));
    flow::login(&mut bank);
    let account = flow::first_account(&mut bank);

    let reply = done(bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()));

    assert_eq!((pending(reply.value()).len(), reply.value().pending_list()), (2, &PendingList::Listed));
}

fn a_challenge_of_the_statement_goes_on_to_the_list<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(separate().sca(Transaction::StatementMt940, Sca::Required));
    let account = flow::first_account(&mut bank);

    let step = bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all());
    let (reply, challenges) = finish_counting(&mut bank, step);

    assert_eq!((challenges, reply.value().booked().count(), pending(reply.value()).len()), (1, 3, 2));
}

fn a_refused_list_keeps_the_transactions<F: Flavour>() {
    let refused = ReturnCode::new(9210).unwrap();
    let (_mock, mut bank) = logged_in::<F>(separate().reject(VMK, refused, "Keine gültige Kontoverbindung"));
    let account = flow::first_account(&mut bank);

    let reply = done(bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()));

    assert_statement_kept(reply.value());
    assert_eq!(failure(reply.value()).dialog(), DialogFate::Alive);
    assert!(failure(reply.value()).to_string().contains("Keine gültige Kontoverbindung"));
    assert!(reply.value().pending_feedback().contains(refused));
    assert!(!reply.feedback().contains(refused), "the reply is about the statement");
    assert!(bank.is_logged_in());
}

fn a_refused_pin_with_the_list_says_so<F: Flavour>() {
    // The transactions are there, but the PIN must not be sent again.
    let wrong_pin = Fault::Refused(ReturnCode::new(9942).unwrap());

    let (_mock, bank, transactions) = fetch::<F>(separate().fault(At::Transaction(VMK), wrong_pin));

    assert_statement_kept(&transactions);
    assert_eq!(failure(&transactions).remedy(), Remedy::AskForPin);
    assert!(!bank.is_logged_in());
}

fn a_lost_or_broken_answer_keeps_the_transactions<F: Flavour>() {
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    for fault in [lost, Fault::Garbage, Fault::Truncated, Fault::WrongDialogId] {
        let (_mock, bank, transactions) = fetch::<F>(separate().fault(At::Transaction(VMK), fault));

        assert_statement_kept(&transactions);
        assert_ne!(failure(&transactions).dialog(), DialogFate::Alive, "{fault:?}");
        assert!(!bank.is_logged_in(), "{fault:?}: the application sees that it must log in again");
    }
    // 0020 without HIVMK and without 3010 says neither "none" nor "these".
    let omitted = [Reshape::Omit(SegmentId::from_static("HIVMK"))];
    let (_mock, _bank, transactions) = fetch::<F>(separate().reshape(At::Transaction(VMK), omitted));
    assert_statement_kept(&transactions);
    failure(&transactions);
    // Nothing left the machine: the dialog is as before.
    let unsent = Fault::ConnectionLost(Delivery::NotSent);
    let (_mock, bank, transactions) = fetch::<F>(separate().fault(At::Transaction(VMK), unsent));
    assert_statement_kept(&transactions);
    assert_eq!((failure(&transactions).dialog(), bank.is_logged_in()), (DialogFate::Alive, true));
}

fn a_call_cancelled_during_the_list_keeps_the_transactions<F: Flavour>() {
    let cancelled = Fault::Cancelled(Delivery::Unknown);

    let (_mock, _bank, transactions) = fetch::<F>(separate().fault(At::Transaction(VMK), cancelled));

    assert_statement_kept(&transactions);
    assert_eq!(failure(&transactions).to_string(), "the call was cancelled");
}

fn a_list_that_cannot_be_read_keeps_the_transactions<F: Flavour>() {
    // No MT942 at all; a message without its account; entries without any
    // currency.
    let broken = [
        &b"<html>Wartung</html>"[..],
        b"\r\n:20:X\r\n:28C:0\r\n:34F:EUR0,\r\n:13D:2601021000+0100\r\n-",
        b"\r\n:20:X\r\n:25:00000000/0532013000\r\n:28C:0\r\n:13D:2601021000+0100\r\n:61:260103D35,00NTRFNONREF\r\n-",
    ];
    for document in broken {
        let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));

        let (_mock, bank, transactions) = fetch::<F>(scenario.pending_items(listed(vec![document.to_vec()])));

        assert_statement_kept(&transactions);
        assert_eq!(failure(&transactions).dialog(), DialogFate::Alive);
        assert!(bank.is_logged_in());
    }
}

fn a_list_that_fails_on_a_later_page_gives_none_of_it<F: Flavour>() {
    // A fragment is no list: its last item may be half there.
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));
    let limits = AccessLimits::default().with_max_pages(1);
    let mock = MockBank::new(scenario.pending_items(items(2)));
    let setup = Setup::builder(fixtures::bank_code(), fixtures::user()).product(fixtures::product()).limits(limits);
    let mut bank = F::built(setup.build().unwrap(), &mock, prepared(&mock), Limits::default());
    flow::login(&mut bank);
    let account = flow::first_account(&mut bank);

    let reply = done(bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()));

    assert_statement_kept(reply.value());
    assert_eq!(failure(reply.value()).dialog(), DialogFate::Alive);
    assert_eq!(mock.ledger().submissions(VMK), 1, "nothing beyond the bound of pages is sent");
    assert!(bank.is_logged_in());
}

fn a_list_beyond_the_bounds_keeps_the_transactions<F: Flavour>() {
    let mut limits = Limits::default();
    limits.max_len = fixtures::statement_document().len();
    let long = listed(vec![vec![b'\n'; limits.max_len + 1]]);
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));
    let mock = MockBank::new(scenario.pending_items(long));
    let mut bank = F::built(mock.setup(), &mock, prepared(&mock), limits);
    flow::login(&mut bank);
    let account = flow::first_account(&mut bank);

    let reply = done(bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()));

    assert_statement_kept(reply.value());
    assert_eq!(failure(reply.value()).remedy(), Remedy::RetryLater);
}

/// An MT942 with one good entry and one whose amount is no amount.
const WITH_GAP: &[u8] = b"\r\n:20:TESTKIT-942\r\n:25:00000000/0532013000\r\n:28C:0\r\n:34F:EURD1,\r\n\
    :13D:2601021000+0100\r\n:61:260103D35,00NTRFNONREF\r\n:61:260103DX,YZNTRFNONREF\r\n-";

fn a_list_with_an_unreadable_entry_is_incomplete_and_no_error<F: Flavour>() {
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));

    let (_mock, _bank, transactions) = fetch::<F>(scenario.pending_items(listed(vec![WITH_GAP.to_vec()])));

    assert_eq!(pending(&transactions), [Some(-3500)], "what could be read");
    let gaps = vec![Gap::UnreadableEntries { count: 1 }];
    assert_eq!(transactions.pending_list(), &PendingList::Incomplete { gaps });
    assert!(!transactions.pending_is_complete());
    assert_eq!(transactions.booked().count(), 3);
}

fn a_list_cut_without_continuation_is_incomplete_and_no_error<F: Flavour>() {
    let cut = Reshape::add(Target::Segment(SegmentId::from_static("HKVMK")), ReturnCode::TOUCHDOWN);

    let (_mock, _bank, transactions) = fetch::<F>(separate().reshape(At::Transaction(VMK), [cut]));

    let gaps = vec![Gap::CutWithoutContinuation];
    assert_eq!(transactions.pending_list(), &PendingList::Incomplete { gaps });
    assert_eq!(pending(&transactions).len(), 2);
}

fn gaps_of_the_statement_are_still_an_error_with_the_list_inside<F: Flavour>() {
    let document = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
        :61:2611171117D0,50NTRFNONREF\r\n:61:2611171117DX,YZNTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), vec![document.to_vec()]);
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement);
    let (_mock, mut bank) = logged_in::<F>(scenario.pending_items(listed(vec![WITH_GAP.to_vec()])));
    let account = flow::first_account(&mut bank);

    let error = bank.transactions_with_pending(&fixtures::credentials(), &account, Period::all()).unwrap_err();

    let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
    assert_eq!(incomplete.gaps(), [Gap::UnreadableEntries { count: 1 }], "the statement's only");
    let partial = incomplete.into_partial::<Transactions>().unwrap().into_value();
    assert_eq!((partial.booked().count(), pending(&partial)), (1, vec![Some(-3500)]));
    assert!(matches!(partial.pending_list(), PendingList::Incomplete { .. }));
}

fn items_marked_as_booked_and_in_another_currency_are_pending_as_sent<F: Flavour>() {
    // [Messages C.2.1.1.5] after a change of the account's currency the
    // answer holds items in both. The second document has the balances of
    // an MT940, whose entries the reader takes for booked: what the bank
    // sends in this answer is not.
    let euros = documents::mt942_pending();
    let euros = [b"\r\n".as_slice(), euros.trim_ascii()].concat();
    let dollars = b"\r\n:20:TESTKIT-940\r\n:25:00000000/0532013000\r\n:28C:0\r\n:60F:C260101USD100,00\r\n\
        :61:2601030103D12,00NTRFNONREF\r\n:62F:C260103USD88,00\r\n-";
    let list = MockPendingItems::segments(fixtures::iban(fixtures::IBAN), vec![vec![euros, dollars.to_vec()]]);
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(mt940(1));

    let (_mock, _bank, transactions) = fetch::<F>(scenario.pending_items(list));

    assert_eq!(transactions.booked().count(), 3, "none of the list is booked");
    let amounts: Vec<_> = transactions
        .pending()
        .filter_map(|line| line.amount())
        .map(|money| (money.value.to_minor_units(2), money.currency.as_str().to_owned()))
        .collect();
    assert_eq!(amounts, [(Some(-3500), "EUR".to_owned()), (Some(-1200), "USD".to_owned())]);
}

fn the_list_alone<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(separate());
    let account = flow::first_account(&mut bank);

    let reply = done(bank.pending_transactions(&fixtures::credentials(), &account));

    assert_eq!((pending(reply.value()).len(), reply.value().pending_list()), (2, &PendingList::Listed));
    assert_eq!((reply.value().booked().count(), reply.value().statements().len()), (0, 0));
    assert_eq!(mock.ledger().submissions(Transaction::StatementMt940), 0);
}

fn the_list_alone_reports_its_gaps_as_an_error<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().pending_items(listed(vec![WITH_GAP.to_vec()])));
    let account = flow::first_account(&mut bank);

    let error = bank.pending_transactions(&fixtures::credentials(), &account).unwrap_err();

    let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
    assert_eq!(incomplete.gaps(), [Gap::UnreadableEntries { count: 1 }]);
    let partial = incomplete.into_partial::<Transactions>().unwrap();
    assert_eq!(pending(partial.value()), [Some(-3500)]);
}

fn the_list_alone_is_refused_where_it_is_not_offered<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().not_offered(VMK));
    let account = flow::first_account(&mut bank);

    let error = bank.pending_transactions(&fixtures::credentials(), &account).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::Transaction { .. })), "{error:?}");
}
