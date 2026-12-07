//! Electronic statements acknowledged page by page, and the PIN changed in
//! the open dialog and, where the bank forces it, in a dialog of its own,
//! blocking (docs/GUIDE.md, "Electronic statements and the PIN"). Runs
//! offline against the mock bank, which hands out one statement per answer
//! and wants each acknowledged.

mod support;

use kontofux_fints::blocking::{Access, Transport};
use kontofux_fints::feedback::{Reply, ReturnCode};
use kontofux_fints::op::{AcknowledgeStatements, ChangePin, ElectronicStatements, Operation, Paged};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Resume, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints_testkit::bank::{MockBank, MockElectronicStatement, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Store, Ui};

/// The most pages the application asks for in one go.
const MAX_PAGES: usize = 50;

/// Application code: turn a challenge into its answer by asking the user.
fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    match challenge {
        Challenge::Tan(c) => {
            let tan = ui.ask_tan_blocking(c.prompt());
            c.answer(tan)
        }
        other => other.cancel(),
    }
}

/// Application code: answer the challenges of a request until it is done.
fn complete<T: Transport, O: Operation>(
    access: &mut Access<T>,
    credentials: &Credentials,
    ui: &Ui,
    mut step: Step<Reply<O::Output>, O>,
) -> Result<Reply<O::Output>, AppError> {
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = access.resume(credentials, answer(ui, challenge))?,
        }
    }
}

fn run(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(&store.load_state()?)?;
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());
    let Step::Done(_) = access.open(&credentials)? else {
        return Err("login challenge: handled as in examples/statement.rs".into());
    };
    let user = access.state().user().ok_or("the access is not set up")?;
    let account = user.accounts().first().ok_or("the user has no account")?.reference().clone();

    // The receipt refers to the answer right before it: store each page,
    // then acknowledge it before the next request.
    let mut request = ElectronicStatements::pdf(account);
    for _ in 0..MAX_PAGES {
        let step = access.execute(&credentials, request.clone())?;
        let page = complete(&mut access, &credentials, ui, step)?;
        for statement in page.value() {
            ui.save(statement.file_name().unwrap_or("statement.pdf"), statement.document().bytes());
        }
        if let Some(acknowledge) = AcknowledgeStatements::of(page.value()) {
            let step = access.execute(&credentials, acknowledge)?;
            complete(&mut access, &credentials, ui, step)?;
        }
        match page.touchdown() {
            Some(touchdown) => request = request.continue_from(touchdown.clone()),
            None => break,
        }
    }

    // The PIN: the change and its TAN are signed with the old PIN, the dialog end with the new one.
    let new_pin = ui.new_pin();
    let step = access.execute(&credentials, ChangePin::new(&new_pin))?;
    complete(&mut access, &credentials, ui, step)?;
    let credentials = Credentials::from(new_pin);
    access.end(&credentials)?;
    ui.show("PIN changed");

    // A bank that forces a change (3916 at the login) admits it alone, in a dialog of its own.
    let Step::Done(opening) = access.open(&credentials)? else {
        return Err("login challenge: handled as in examples/statement.rs".into());
    };
    let forced = opening.feedback().contains(ReturnCode::PIN_CHANGE_FORCED);
    access.end(&credentials)?;
    if forced {
        let next_pin = ui.new_pin();
        match access.manage(&credentials, ChangePin::new(&next_pin))? {
            // Ended by `manage`, signed with the new PIN.
            Step::Done(reply) => reply.feedback().iter().for_each(|feedback| ui.show_feedback(feedback)),
            // Answered with `resume`, which ends the dialog with the new PIN too.
            Step::Challenge(challenge) => {
                let Step::Done(_) = access.resume(&credentials, answer(ui, challenge))? else {
                    return Err("a second challenge: answered like the first".into());
                };
            }
        }
    }
    Ok(())
}

/// The bank: two PDF statements of the account, one per answer, each to be
/// acknowledged.
fn demo_bank() -> MockBank {
    let iban = fixtures::iban(fixtures::IBAN);
    let scenario = Scenario::new()
        .statement_receipts(true)
        .electronic_statements_per_page(1)
        .electronic_statement(MockElectronicStatement::new(iban.clone(), 11, fixtures::pdf_document(11)))
        .electronic_statement(MockElectronicStatement::new(iban, 12, fixtures::pdf_document(12)));
    MockBank::new(scenario)
}

fn main() {
    let (bank, store) = (demo_bank(), Store::default());
    // The state the first-time setup stored (examples/setup.rs).
    let stored = support::set_up_state(&bank).and_then(|state| store.save_state(&state));
    if let Err(error) = stored.and_then(|()| run(&Ui, &store, bank)) {
        println!("stopped: {error}");
        std::process::exit(1);
    }
}
