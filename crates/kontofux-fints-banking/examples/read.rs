//! Accounts, balance, transactions and electronic statements in banking
//! terms, blocking (docs/GUIDE.md, "Reading"). Runs offline against the
//! mock bank.

mod support;

use kontofux_fints_banking::blocking::{Bank, Store, Transport};
use kontofux_fints_banking::{Credentials, Error, PendingList, Period, Reply, Request, Step};
use kontofux_fints_testkit::bank::{MockElectronicStatement, MockPendingItems, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Ui};

/// Application code, written once: answer challenges until a call is done.
/// It works for every call, because `resume` continues whatever returned
/// the challenge.
fn finish<T: Transport, S: Store, O: Request>(
    bank: &mut Bank<T, S>,
    credentials: &Credentials,
    ui: &Ui,
    mut step: Step<Reply<O::Value>, O>,
) -> Result<Reply<O::Value>, Error> {
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = bank.resume(credentials, ui.answer(challenge))?,
        }
    }
}

fn run(ui: &Ui) -> Result<(), AppError> {
    let statement = MockElectronicStatement::new(fixtures::iban(fixtures::IBAN), 1, fixtures::pdf_document(1));
    let pending = MockPendingItems::new(fixtures::iban(fixtures::IBAN), vec![fixtures::pending_items_document()]);
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement);
    let scenario = scenario.pending_items(pending).sca(Transaction::PendingTransactions, Sca::Required);
    let mock = support::demo_bank(scenario);
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    // Once: synchronise (example `banking-setup`). Then the dialog; a
    // login can need the user as well.
    let synchronized = bank.synchronize(&credentials)?;
    finish(&mut bank, &credentials, ui, synchronized)?;
    let login = bank.login(&credentials)?;
    finish(&mut bank, &credentials, ui, login)?;

    let accounts = bank.accounts(&credentials)?;
    let accounts = finish(&mut bank, &credentials, ui, accounts)?;
    let account = accounts.value().first().ok_or("the user has no account")?;

    let balance = bank.balance(&credentials, account)?;
    let balance = finish(&mut bank, &credentials, ui, balance)?;
    ui.show(&format!("booked: {}", balance.value().booked().amount()));
    // Every return code of the bank is still there.
    balance.feedback().warnings().for_each(|warning| ui.show(&format!("bank: {warning}")));

    // Typed entries: the facade pages, joins and reads; complete, or
    // `Error::Incomplete` with what was read inside.
    let since = Period::since(fixtures::date(1, 1));
    let transactions = match bank.transactions(&credentials, account, since) {
        Err(Error::Incomplete(incomplete)) => {
            ui.show(&format!("not all the bank holds: {incomplete}"));
            return Ok(());
        }
        other => other?,
    };
    let transactions = finish(&mut bank, &credentials, ui, transactions)?;
    // One line per booked transaction; a batch the bank itemised gives one
    // per transaction in it (`booked_entries` has what the bank booked).
    for transaction in transactions.value().booked() {
        let counterparty = transaction.counterparty().and_then(|party| party.name()).unwrap_or("?");
        let purpose = transaction.remittance().unstructured().join(" ");
        let amount = transaction.amount().map_or_else(|| "?".to_owned(), |amount| amount.to_string());
        ui.show(&format!("{:?} {amount} {counterparty}: {purpose}", transaction.booking_date()));
    }

    // The transactions not booked yet, also where the bank names them only
    // in a list of its own.
    let current = bank.transactions_with_pending(&credentials, account, since)?;
    let current = finish(&mut bank, &credentials, ui, current)?.into_value();
    match current.pending_list() {
        // All there are, also none: they replace what the application kept.
        _ if current.pending_is_complete() => ui.show(&format!("{} pending", current.pending().count())),
        // The bank may ask for a TAN: only with the user there to answer.
        PendingList::TanRequired => {
            let listed = bank.pending_transactions(&credentials, account)?;
            let listed = finish(&mut bank, &credentials, ui, listed)?;
            ui.show(&format!("{} pending", listed.value().pending().count()));
        }
        // Not all, or not known: what the application kept stays.
        list => ui.show(&format!("pending transactions unknown: {list:?}")),
    }

    // Electronic statements: stored first, acknowledged afterwards.
    let documents = bank.statement_documents(&credentials, account)?;
    let documents = finish(&mut bank, &credentials, ui, documents)?;
    for statement in documents.value().statements() {
        let name = statement.safe_file_name().unwrap_or_else(|| "statement.pdf".to_owned());
        ui.save(&name, statement.document().bytes());
    }
    bank.acknowledge_documents(&credentials, documents.value())?;

    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("reading stopped: {error}");
        std::process::exit(1);
    }
}
