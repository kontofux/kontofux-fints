//! Reading: accounts, balances, and statements that the bank cuts into
//! pages (ARCHITECTURE §9.2, §9.3; GUIDE "Reading"; [Formals B.6.3]).

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::limits::{LimitKind, Limits};
use kontofux_fints::op::{
    Accounts, Balance, Booked, PayloadFormat, Statement, StatementCollector, StatementDocuments, StatementFormat,
};
use kontofux_fints::sca::Step;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints_testkit::bank::{MockAccount, MockBalance, MockBank, MockStatement, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, answer, done, session};
use crate::support::{Driver, Flavour};

/// The access of a test without a store.
type Plain<F> = <F as Flavour>::Access<MemoryStore>;

/// Enough for the test statements.
const MAX_STATEMENT: usize = 1 << 20;

fn statement_in(pages: usize) -> MockStatement {
    MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(pages))
}

/// What a client got from all pages of a statement.
#[derive(Debug)]
struct Collected {
    /// Per page: whether it had a touchdown point.
    touchdowns: Vec<bool>,
    /// How many challenges were answered on the way.
    challenges: usize,
    documents: StatementDocuments,
}

impl Collected {
    /// The booked documents' bytes.
    fn booked(&self) -> Vec<&[u8]> {
        self.documents.booked().iter().map(|document| document.bytes()).collect()
    }

    /// The format of the booked documents (all have the same).
    fn format(&self) -> Option<&PayloadFormat> {
        self.documents.booked().first().map(|document| document.format())
    }
}

/// Requests every page of `op`, answering challenges, and collects them.
fn collect<D: Driver>(access: &mut D, op: Statement) -> Result<Collected, Error> {
    let credentials = fixtures::credentials();
    let mut statement = StatementCollector::new(MAX_STATEMENT);
    let (mut touchdowns, mut challenges) = (Vec::new(), 0);
    let mut pages = access.pages(&credentials, op);
    let mut next = D::next_page(&mut pages);
    while let Some(page) = next {
        next = match page? {
            Step::Done(reply) => {
                touchdowns.push(reply.touchdown().is_some());
                statement.push(reply.into_value()).unwrap();
                D::next_page(&mut pages)
            }
            Step::Challenge(challenge) => {
                challenges += 1;
                Some(D::resume_page(&mut pages, answer(challenge)))
            }
        };
    }
    Ok(Collected { touchdowns, challenges, documents: statement.finish() })
}

/// Bytes as slices, for comparing lists of documents.
fn slices(documents: &[Vec<u8>]) -> Vec<&[u8]> {
    documents.iter().map(Vec::as_slice).collect()
}

/// The statement request for the first account that names the camt
/// version of the test statements.
fn camt_request() -> Statement {
    Statement::of(fixtures::account()).prefer(StatementFormat::Camt).camt_schemas([fixtures::camt_052()])
}

both_drivers!(
    accounts_lists_the_users_sepa_accounts,
    accounts_pair_each_sepa_account_with_its_own_user_parameters,
    a_balance_keeps_every_amount_and_the_banks_warnings,
    a_balance_the_bank_does_not_have_is_declined_and_the_dialog_stays,
    a_statement_in_pages_joins_to_the_banks_document,
    a_camt_statement_keeps_its_schema,
    camt_pages_carry_complete_documents_that_are_never_joined,
    camt_is_requested_in_the_named_versions_the_bank_lists,
    without_a_named_camt_version_the_statement_comes_as_mt940,
    the_preferred_format_is_used_only_where_the_bank_offers_it,
    a_page_that_needs_a_tan_is_answered_and_the_pages_go_on,
    a_challenge_on_a_later_page_keeps_the_pages_before_it,
    the_next_page_while_a_challenge_is_unanswered_is_detached_once,
    the_pages_end_after_the_first_error,
    paging_is_bounded_by_the_limits,
    no_entries_is_an_empty_page_not_an_error,
);

fn accounts_lists_the_users_sepa_accounts<F: Flavour>() {
    let accounts = vec![
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).product_name("Girokonto"),
        MockAccount::new(fixtures::iban(fixtures::SECOND_IBAN), fixtures::HOLDER),
    ];
    let (_bank, mut access) = session::<F>(Scenario::new().accounts(accounts));

    let accounts = done(access.execute(&fixtures::credentials(), Accounts::all())).into_value();

    let ibans: Vec<_> =
        accounts.iter().filter_map(|account| account.reference().iban()).map(|iban| iban.as_str()).collect();
    assert_eq!(ibans, [fixtures::IBAN, fixtures::SECOND_IBAN]);
    assert_eq!(accounts[0].product_name(), Some("Girokonto"));
    assert!(accounts[0].permits(Transaction::Balance.segment()));
}

fn accounts_pair_each_sepa_account_with_its_own_user_parameters<F: Flavour>() {
    // HISPA and HIUPD name an account by its number; the mock bank lists
    // them in opposite orders, and the UPD has an account HISPA does not
    // [Messages C.10.1.3, Formals E.3].
    let accounts = vec![
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).product_name("Girokonto"),
        MockAccount::new(fixtures::iban(fixtures::SECOND_IBAN), fixtures::PAYEE)
            .product_name("Tagesgeld")
            .forbid(Transaction::CreditTransfer),
        MockAccount::new(fixtures::iban(fixtures::PAYEE_IBAN), "Depot Inhaber").product_name("Depot").not_sepa(),
    ];
    let (_bank, mut access) = session::<F>(Scenario::new().accounts(accounts));

    let accounts = done(access.execute(&fixtures::credentials(), Accounts::all())).into_value();

    let listed: Vec<_> = accounts
        .iter()
        .map(|account| {
            let iban = account.reference().iban().map(|iban| iban.as_str().to_owned());
            (iban, account.holder().to_owned(), account.product_name().map(str::to_owned))
        })
        .collect();
    assert_eq!(
        listed,
        [
            (Some(fixtures::IBAN.to_owned()), fixtures::HOLDER.to_owned(), Some("Girokonto".to_owned())),
            (Some(fixtures::SECOND_IBAN.to_owned()), fixtures::PAYEE.to_owned(), Some("Tagesgeld".to_owned())),
        ],
        "only SEPA accounts, each with its own holder and product"
    );
    assert!(accounts[0].permits(Transaction::CreditTransfer.segment()));
    assert!(!accounts[1].permits(Transaction::CreditTransfer.segment()), "the permissions of its own UPD entry");
}

fn a_balance_keeps_every_amount_and_the_banks_warnings<F: Flavour>() {
    let warning = ReturnCode::new(3997).unwrap();
    let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(123_456), fixtures::date(1, 2))
        .pending(fixtures::euros(100_000))
        .available(fixtures::euros(150_000));
    let scenario = Scenario::new().balance(balance).warning(warning, "Hinweis: Wartungsarbeiten am Sonntag");
    let (_bank, mut access) = session::<F>(scenario);

    let reply = done(access.execute(&fixtures::credentials(), Balance::of(fixtures::account())));

    assert_eq!(reply.value().booked().amount(), fixtures::euros(123_456));
    assert_eq!(reply.value().booked().date(), fixtures::date(1, 2));
    assert_eq!(reply.value().pending().map(|entry| entry.amount()), Some(fixtures::euros(100_000)));
    assert_eq!(reply.value().available(), Some(fixtures::euros(150_000)));
    // Nothing is swallowed: the warning is there with the bank's text.
    let kept = reply.feedback().find(warning).expect("the warning");
    assert_eq!(kept.text(), "Hinweis: Wartungsarbeiten am Sonntag");
    assert!(reply.feedback().warnings().any(|feedback| feedback.code() == warning));
}

fn a_balance_the_bank_does_not_have_is_declined_and_the_dialog_stays<F: Flavour>() {
    // No balance in the scenario: the bank answers 3010 "Es liegen keine
    // Einträge vor" without HISAL [Messages C.2.1.2, Codes B.3]. That is a
    // well-formed answer, not a broken dialog.
    let (bank, mut access) = session::<F>(Scenario::new());
    let (credentials, ended) = (fixtures::credentials(), bank.ledger().dialogs_ended());

    let error = access.execute(&credentials, Balance::of(fixtures::account())).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("{error:?}") };
    assert!(rejection.feedback().contains(ReturnCode::NO_ENTRIES), "the bank's code is kept");
    assert!(access.dialog_state() == DialogState::Open, "the dialog stays open");
    done(access.execute(&credentials, Accounts::all()));
    access.end(&credentials).unwrap();
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1, "ended as one dialog");
}

fn a_statement_in_pages_joins_to_the_banks_document<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().statement(statement_in(3)));
    let op = Statement::of(fixtures::account()).since(fixtures::date(1, 1)).prefer(StatementFormat::Mt940);

    let collected = collect(&mut access, op).unwrap();

    assert_eq!(collected.touchdowns, [true, true, false], "every page but the last has a touchdown point");
    assert_eq!(collected.format(), Some(&PayloadFormat::Mt940));
    assert_eq!(collected.booked(), [fixtures::statement_document().as_slice()], "one document, joined");
    assert_eq!(bank.ledger().submissions(Transaction::StatementMt940), 3);
}

fn a_camt_statement_keeps_its_schema<F: Flavour>() {
    let statement =
        MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), fixtures::camt_documents(1, 2));
    let (bank, mut access) = session::<F>(Scenario::new().statement(statement));

    let collected = collect(&mut access, camt_request()).unwrap();

    assert_eq!(collected.format(), Some(&PayloadFormat::Sepa(fixtures::camt_052())));
    assert_eq!(collected.booked(), slices(&fixtures::camt_documents(1, 2)), "opaque bytes, unchanged");
    assert_eq!(bank.ledger().submissions(Transaction::StatementCamt), 2);
}

fn camt_pages_carry_complete_documents_that_are_never_joined<F: Flavour>() {
    // "Gebuchte camt-Umsätze" holds 1..n complete camt.052 messages per
    // page [Messages C.2.3.1.1.1]: two on the first page, one on the second.
    let pages = vec![fixtures::camt_documents(1, 2), fixtures::camt_documents(3, 1)];
    let statement = MockStatement::camt_documents(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), pages);
    let (_bank, mut access) = session::<F>(Scenario::new().statement(statement.clone()));
    let credentials = fixtures::credentials();

    let first = done(access.execute(&credentials, camt_request()));

    let Some(Booked::Documents(documents)) = first.value().booked.clone() else { panic!("{:?}", first.value().booked) };
    assert_eq!(documents.len(), 2, "each document of the page on its own");
    let collected = collect(&mut access, camt_request()).unwrap();
    assert_eq!(collected.booked(), slices(&statement.booked_documents()));
    assert_eq!(collected.booked().len(), 3);
}

fn camt_is_requested_in_the_named_versions_the_bank_lists<F: Flavour>() {
    // HKCAZ names the camt messages the client supports, as the BPD allow
    // them [Messages C.2.3.1.1.1, "Unterstützte camt-messages"].
    let scenario = Scenario::new().camt_schemas(vec![fixtures::camt_052_v2(), fixtures::camt_052()]).statement(
        MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), fixtures::camt_documents(1, 1)),
    );
    let (bank, mut access) = session::<F>(scenario);
    let unknown = kontofux_fints::types::SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:camt.052.001.99").unwrap();
    let op = camt_request().camt_schemas([fixtures::camt_052(), unknown]);

    collect(&mut access, op).unwrap();

    assert_eq!(bank.ledger().camt_schemas_named(), [vec![fixtures::camt_052()]]);
}

fn without_a_named_camt_version_the_statement_comes_as_mt940<F: Flavour>() {
    // The library reads no camt, so it cannot name a version on its own.
    let (bank, mut access) = session::<F>(Scenario::new().statement(statement_in(1)));
    let op = Statement::of(fixtures::account()).prefer(StatementFormat::Camt);

    let collected = collect(&mut access, op).unwrap();

    assert_eq!(collected.format(), Some(&PayloadFormat::Mt940));
    assert_eq!(bank.ledger().submissions(Transaction::StatementCamt), 0);
}

fn the_preferred_format_is_used_only_where_the_bank_offers_it<F: Flavour>() {
    let scenario = Scenario::new().not_offered(Transaction::StatementCamt).statement(statement_in(1));
    let (bank, mut access) = session::<F>(scenario);

    let collected = collect(&mut access, camt_request()).unwrap();

    assert_eq!(collected.format(), Some(&PayloadFormat::Mt940));
    assert_eq!(bank.ledger().submissions(Transaction::StatementCamt), 0);
}

fn a_page_that_needs_a_tan_is_answered_and_the_pages_go_on<F: Flavour>() {
    let scenario = Scenario::new().statement(statement_in(2)).sca(Transaction::StatementMt940, Sca::Required);
    let (_bank, mut access) = session::<F>(scenario);

    let collected = collect(&mut access, Statement::of(fixtures::account())).unwrap();

    assert_eq!(collected.touchdowns.len(), 2);
    assert_eq!(collected.booked(), [fixtures::statement_document().as_slice()]);
}

fn a_challenge_on_a_later_page_keeps_the_pages_before_it<F: Flavour>() {
    // Banks ask for a TAN for older transactions, which come on later
    // pages; the record cut between pages 1 and 2 must still join.
    let scenario = Scenario::new().statement(statement_in(3)).sca_on_page(Transaction::StatementMt940, 2);
    let (bank, mut access) = session::<F>(scenario);

    let collected = collect(&mut access, Statement::of(fixtures::account())).unwrap();

    assert_eq!(collected.challenges, 1, "only the second page needed the user");
    assert_eq!(collected.touchdowns, [true, true, false]);
    assert_eq!(collected.booked(), [fixtures::statement_document().as_slice()]);
    assert_eq!(bank.ledger().submissions(Transaction::StatementMt940), 3, "no page was asked for twice");
}

fn the_next_page_while_a_challenge_is_unanswered_is_detached_once<F: Flavour>() {
    let scenario = Scenario::new().statement(statement_in(2)).sca(Transaction::StatementMt940, Sca::Required);
    let (_bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let mut pages = access.pages(&credentials, Statement::of(fixtures::account()));

    let first = <Plain<F> as Driver>::next_page(&mut pages);
    assert!(matches!(first, Some(Ok(Step::Challenge(_)))), "{first:?}");
    let second = <Plain<F> as Driver>::next_page(&mut pages);
    assert!(matches!(second, Some(Err(Error::Busy))), "{second:?}");
    let third = <Plain<F> as Driver>::next_page(&mut pages);
    assert!(third.is_none(), "the error is yielded once: a loop over the pages ends");
}

fn the_pages_end_after_the_first_error<F: Flavour>() {
    let refused = ReturnCode::new(9010).unwrap();
    let scenario = Scenario::new().statement(statement_in(2)).reject(Transaction::StatementMt940, refused, "Abgelehnt");
    let (_bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let mut pages = access.pages(&credentials, Statement::of(fixtures::account()));

    let first = <Plain<F> as Driver>::next_page(&mut pages);
    assert!(matches!(first, Some(Err(Error::Rejected(_)))), "{first:?}");
    assert!(<Plain<F> as Driver>::next_page(&mut pages).is_none());
}

fn paging_is_bounded_by_the_limits<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().statement(statement_in(3)));
    let mut limits = Limits::default();
    limits = limits.with_max_pages(2);
    let setup = Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .limits(limits)
        .build()
        .unwrap();
    let mut access = F::build(setup, &bank, AccessState::new());
    flow::set_up(&mut access);
    flow::login(&mut access);

    let error = collect(&mut access, Statement::of(fixtures::account())).unwrap_err();

    assert!(matches!(&error, Error::Limit(limit) if limit.kind() == LimitKind::Pages), "{error:?}");
    assert_eq!(bank.ledger().submissions(Transaction::StatementMt940), 2, "nothing beyond the bound is sent");
}

fn no_entries_is_an_empty_page_not_an_error<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new());

    let page = done(access.execute(&fixtures::credentials(), Statement::of(fixtures::account())));

    assert!(page.value().booked.is_none() & page.value().pending.is_none());
    assert!(page.touchdown().is_none());
    assert!(page.feedback().contains(ReturnCode::NO_ENTRIES));
}
