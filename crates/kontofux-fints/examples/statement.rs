//! Balance and transactions with pagination, blocking
//! (docs/ARCHITECTURE.md §18.2). Runs offline against the mock bank, which
//! sends the statement as two camt pages and asks for a TAN for the second.

mod support;

use kontofux_fints::blocking::{Access, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{Accounts, Balance, Operation, Statement, StatementCollector, StatementFormat};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Resume, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::Date;
use kontofux_fints_testkit::bank::{MockBalance, MockBank, MockStatement, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Store, Ui, formats};

/// The most the application is willing to hold of one statement.
const MAX_STATEMENT_BYTES: usize = 32 * 1024 * 1024;

/// Application code: turn a challenge into its answer by asking the user.
fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    match challenge {
        Challenge::Tan(c) => {
            let tan = ui.ask_tan_blocking(c.prompt());
            c.answer(tan)
        }
        Challenge::Decoupled(c) => {
            ui.show_approval_request(c.prompt());
            std::thread::sleep(c.prompt().wait());
            c.poll()
        }
        other => other.cancel(),
    }
}

/// Application code: open a dialog, answering a login challenge if needed.
fn login<T: Transport>(access: &mut Access<T>, credentials: &Credentials, ui: &Ui) -> Result<Reply<()>, AppError> {
    let mut step = access.open(credentials)?;
    loop {
        match step {
            Step::Done(opening) => return Ok(opening),
            Step::Challenge(challenge) => {
                step = access.resume(credentials, answer(ui, challenge))?;
            }
        }
    }
}

fn run(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(&store.load_state()?)?;
    let saved_revision = state.revision();
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());
    login(&mut access, &credentials, ui)?;

    let Step::Done(accounts) = access.execute(&credentials, Accounts::all())? else {
        return Err("listing accounts needs no authorisation".into());
    };
    let account = accounts.value().first().ok_or("the user has no account")?;

    let Step::Done(balance) = access.execute(&credentials, Balance::of(account))? else {
        return Err("this application does not authorise balance requests".into());
    };
    ui.show(&format!("booked balance: {:?}", balance.value().booked().amount()));
    balance.feedback().warnings().for_each(|warning| ui.show_feedback(warning)); // nothing is swallowed

    // The bank decides where a response is cut. camt needs the versions the application reads;
    // the collector joins MT940 fragments and keeps camt documents apart.
    let since = Date::new(2026, 1, 1)?;
    let request =
        Statement::of(account).since(since).prefer(StatementFormat::Camt).camt_schemas(formats::camt052::schemas());
    let mut statement = StatementCollector::new(MAX_STATEMENT_BYTES);
    let mut pages = access.pages(&credentials, request);
    let mut next = pages.next();
    while let Some(page) = next {
        next = match page? {
            Step::Done(reply) => {
                statement.push(reply.into_value())?;
                pages.next()
            }
            // Banks ask for a TAN for older transactions; answer and go on.
            Step::Challenge(challenge) => Some(pages.resume(answer(ui, challenge))),
        };
    }
    access.end(&credentials)?;

    if access.state().revision() != saved_revision {
        store.save_state(&access.state().to_bytes())?;
    }
    for document in statement.finish().booked() {
        let entries = formats::camt052::parse(document.bytes())?; // companion crate, optional
        ui.show(&format!("{} booked transactions", entries.len()));
    }
    Ok(())
}

/// The bank: an account with a balance and two camt pages of transactions,
/// the second only with a TAN.
fn demo_bank() -> MockBank {
    let iban = fixtures::iban(fixtures::IBAN);
    let pages = vec![formats::camt052::sample(1, 2), formats::camt052::sample(2, 1)];
    let scenario = Scenario::new()
        .balance(MockBalance::new(iban.clone(), fixtures::euros(123_456), fixtures::date(1, 2)))
        .statement(MockStatement::camt(iban, fixtures::camt_052(), pages))
        .sca_on_page(Transaction::StatementCamt, 2);
    MockBank::new(scenario)
}

fn main() {
    let (bank, store) = (demo_bank(), Store::default());
    // The state the first-time setup stored (examples/setup.rs).
    let stored = support::set_up_state(&bank).and_then(|state| store.save_state(&state));
    if let Err(error) = stored.and_then(|()| run(&Ui, &store, bank)) {
        println!("statement stopped: {error}");
        std::process::exit(1);
    }
}
