//! GUIDE "Challenges", "Setup" and "Reading: with the core", and
//! ARCHITECTURE §18.2: the blocking driver.

use kontofux_fints::Error;
use kontofux_fints::blocking::{self};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{
    Accounts, Balance, CreditTransfer, Operation, Statement, StatementCollector, StatementFormat,
};
use kontofux_fints::sca::{Challenge, DecoupledChallenge, PayeeChallenge, PayeeStatus, Resume, Step, TanChallenge};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::OrderRef;
use kontofux_fints_testkit::bank::{MockBalance, MockBank, MockStatement, MockTanMethod, PayeeOutcome, Sca, Scenario};
use kontofux_fints_testkit::fixtures;

use super::{AppError, CHALLENGE_TEXT, NOTICE, blocking_access};
use crate::support::ui::Ui;

// --- GUIDE "Challenges: showing and answering them" (blocking) ---

/// One function for every operation: a challenge in, its answer out.
pub(super) fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    if let Some(error) = challenge.not_sent() {
        ui.show(&format!("not sent ({error}), trying again"));
    }
    match challenge {
        Challenge::Tan(challenge) => answer_tan(ui, challenge),
        Challenge::Decoupled(challenge) => answer_decoupled(ui, challenge),
        Challenge::Payee(challenge) => answer_payee(ui, challenge),
        // A kind this application does not know yet: abandon the order.
        other => other.cancel(),
    }
}

fn answer_tan<O: Operation>(ui: &Ui, challenge: TanChallenge<O>) -> Resume<O> {
    let prompt = challenge.prompt();
    if let Some(medium) = prompt.medium() {
        ui.show(&format!("use the TAN medium \"{medium}\""));
    }
    let tan = ui.ask_tan(prompt);
    challenge.answer(tan)
}

fn answer_decoupled<O: Operation>(ui: &Ui, challenge: DecoupledChallenge<O>) -> Resume<O> {
    let prompt = challenge.prompt();
    ui.show_approval_request(prompt);
    if prompt.polls_left() == Some(0) {
        return challenge.cancel();
    }
    ui.wait(prompt.wait());
    challenge.poll()
}

fn answer_payee<O: Operation>(ui: &Ui, challenge: PayeeChallenge<O>) -> Resume<O> {
    let check = challenge.check();
    match check.status() {
        PayeeStatus::Pending { wait: delay } => {
            ui.wait(*delay);
            return challenge.poll();
        }
        PayeeStatus::CloseMatch { actual_name: Some(name) } => {
            ui.show(&format!("the account belongs to \"{name}\""));
        }
        other => ui.show(&format!("payee check: {other:?}")),
    }
    if ui.confirm_payee(check) { challenge.confirm() } else { challenge.cancel() }
}

/// Runs an operation in the open dialog and answers challenges until it is
/// done.
fn authorise<O: Operation>(access: &mut blocking::Access<MockBank>, ui: &Ui, op: O) -> Result<Reply<O::Output>, Error> {
    let credentials = ui.credentials();
    let mut step = access.execute(&credentials, op)?;
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = access.resume(&credentials, answer(ui, challenge))?,
        }
    }
}

/// A login can end in a challenge too; `resume` completes it, whichever
/// call the challenge came from.
pub(super) fn login<S: blocking::Store>(
    access: &mut blocking::Access<MockBank, S>,
    ui: &Ui,
) -> Result<Reply<()>, Error> {
    let credentials = ui.credentials();
    let mut step = access.open(&credentials)?;
    loop {
        match step {
            Step::Done(opening) => return Ok(opening),
            Step::Challenge(challenge) => step = access.resume(&credentials, answer(ui, challenge))?,
        }
    }
}

#[test]
fn guide_setup_synchronise_then_choose() -> Result<(), AppError> {
    let ui = Ui::new();
    let bank = MockBank::new(Scenario::new().login_sca(Sca::Required));
    let mut access = blocking_access(&bank);

    // 3. Synchronise once: system id, parameter data, TAN methods.
    let credentials = ui.credentials();
    let summary = match access.synchronize(&credentials)? {
        Step::Done(reply) => reply.into_value(),
        Step::Challenge(mut challenge) => loop {
            // The synchronisation ends its dialog itself, also after a challenge.
            match access.resume(&credentials, answer(&ui, challenge))? {
                Step::Done(reply) => break reply.into_value(),
                Step::Challenge(next) => challenge = next,
            }
        },
    };
    assert!(summary.new_system_id());

    // 4. The user chooses how to authorise. A decision on the state: no I/O.
    if access.state().selected_tan_method().is_none() {
        let method = access.state().tan_methods().first().ok_or("the bank allows no TAN method")?;
        access.select_tan_method(method.id())?;
    }
    assert!(access.state().selected_tan_method().is_some());

    // 5. Keep the state.
    let kept = access.state().to_bytes();
    assert_eq!(AccessState::from_bytes(&kept)?.system_id(), access.state().system_id());
    Ok(())
}

#[test]
fn guide_challenges_every_kind_through_one_answer_function() -> Result<(), AppError> {
    let ui = Ui::new();
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App")
        .challenge_text(CHALLENGE_TEXT)
        .approve_after_polls(1);
    let outcome = PayeeOutcome::CloseMatch { actual_name: "Max Mustermann GmbH".to_owned() };
    let bank = MockBank::new(Scenario::new().tan_method(method).payee_check(outcome).payee_notice(NOTICE));
    let mut access = blocking_access(&bank);
    set_up(&mut access, &ui)?;
    login(&mut access, &ui)?;

    let order = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"))
        .with_reference(OrderRef::new("payment-000042")?);
    let receipt = authorise(&mut access, &ui, order)?;
    access.end(&ui.credentials())?;

    assert!(receipt.value().processing_reference().is_some());
    assert!(ui.has_shown("the account belongs to \"Max Mustermann GmbH\""));
    assert!(ui.has_shown(NOTICE), "the notice is shown unaltered before the user confirms");
    assert!(ui.has_shown(CHALLENGE_TEXT), "the approval request is shown unaltered");
    assert_eq!(ui.waited().len(), 2, "two polls, each after the bank's wait");
    Ok(())
}

#[test]
fn guide_a_declined_payee_check_cancels_the_order() -> Result<(), AppError> {
    let ui = Ui::declining_payees();
    let bank = MockBank::new(Scenario::new().payee_check(PayeeOutcome::NoMatch).payee_notice(NOTICE));
    let mut access = blocking_access(&bank);
    set_up(&mut access, &ui)?;
    login(&mut access, &ui)?;
    let order = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"));

    let error = authorise(&mut access, &ui, order).unwrap_err();

    // `Error::Cancelled` when the user declined; the dialog stays open.
    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert!(ui.has_shown(NOTICE));
    assert!(bank.ledger().executed().is_empty());
    access.end(&ui.credentials())?;
    Ok(())
}

/// GUIDE "Setup" steps 3 and 4 as one helper for the flows after it.
fn set_up(access: &mut blocking::Access<MockBank>, ui: &Ui) -> Result<(), AppError> {
    let credentials = ui.credentials();
    if let Step::Challenge(challenge) = access.synchronize(&credentials)? {
        let resume = answer(ui, challenge);
        access.resume(&credentials, resume)?.into_done().map_err(|_| "a second challenge")?;
    }
    if access.state().selected_tan_method().is_none() {
        let id = ui.choose_tan_method(access.state().tan_methods()).ok_or("no TAN method available")?;
        access.select_tan_method(id)?;
    }
    Ok(())
}

// --- ARCHITECTURE §18.2 / GUIDE "Reading: with the core" (blocking) ---

#[test]
fn guide_statement_with_pages() -> Result<(), AppError> {
    const MAX_STATEMENT_BYTES: usize = 1 << 20;
    let ui = Ui::new();
    let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(88_050), fixtures::date(1, 4));
    let statement =
        MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), fixtures::camt_documents(1, 3));
    let bank = MockBank::new(Scenario::new().balance(balance).statement(statement));
    let mut access = blocking_access(&bank);
    set_up(&mut access, &ui)?;
    let credentials = ui.credentials();
    login(&mut access, &ui)?;

    let Step::Done(accounts) = access.execute(&credentials, Accounts::all())? else {
        return Err("listing accounts needs no authorisation".into());
    };
    let account = accounts.value().first().ok_or("the user has no account")?;

    let Step::Done(balance) = access.execute(&credentials, Balance::of(account))? else {
        return Err("this application does not authorise balance requests".into());
    };
    assert_eq!(balance.value().booked().amount(), fixtures::euros(88_050));

    let since = kontofux_fints::types::Date::new(2026, 1, 1)?;
    let request =
        Statement::of(account).since(since).prefer(StatementFormat::Camt).camt_schemas([fixtures::camt_052()]);
    let mut statement = StatementCollector::new(MAX_STATEMENT_BYTES);
    let mut pages = access.pages(&credentials, request);
    let mut next = pages.next();
    while let Some(page) = next {
        next = match page? {
            Step::Done(reply) => {
                statement.push(reply.into_value())?;
                pages.next()
            }
            Step::Challenge(challenge) => Some(pages.resume(answer(&ui, challenge))),
        };
    }
    access.end(&credentials)?;

    // camt pages are complete documents, kept apart [Messages C.2.3.1.1.1].
    let documents = statement.finish();
    let booked: Vec<&[u8]> = documents.booked().iter().map(|document| document.bytes()).collect();
    assert_eq!(booked, fixtures::camt_documents(1, 3).iter().map(Vec::as_slice).collect::<Vec<_>>());
    Ok(())
}
