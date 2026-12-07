//! An access with a store: the driver persists by itself, a restart finds
//! what was pending, and an order with an unknown outcome is not forgotten
//! (docs/GUIDE.md, "Storage", "After a restart", "An order in doubt").
//! Runs offline against the mock bank: a first run submits a transfer and
//! ends while it waits for the approval; the next run finds it still
//! waiting, the one after that sees it approved.

mod support;

use kontofux_fints::Error;
use kontofux_fints::blocking::{Access, Store, Transport};
use kontofux_fints::feedback::Diagnostic;
use kontofux_fints::op::{CreditTransfer, OperationKind};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Step};
use kontofux_fints::types::OrderRef;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Scenario};
use kontofux_fints_testkit::fixtures;
use support::formats::pain001;
use support::{AppError, MemoryStore, Ui};

/// Start of every run: load the access and look at what the last run left.
fn start<T: Transport, S: Store>(transport: T, store: S, ui: &Ui) -> Result<Access<T, S>, AppError> {
    // The state, a pending challenge and unfinished orders come from the
    // store. Nothing is sent to the bank.
    let mut access = Access::builder(support::setup()?, transport).store(store).load()?;

    // 1. Orders whose outcome nobody knows: a previous run sent one, or was
    //    about to, and no definite answer was stored. Never send it again
    //    on the strength of this alone.
    let in_doubt: Vec<_> = access.orders_in_doubt().to_vec();
    for intent in in_doubt {
        let order = intent.order();
        ui.show(&format!(
            "The order {} ({:?}, {:?}) from {} {} may or may not have been executed. Please check the account.",
            payment(intent.reference()),
            order.kind(),
            order.stage(),
            intent.recorded_at().date(),
            intent.recorded_at().time(),
        ));
        // Once the user has looked (here: at once), the entry is resolved.
        access.resolve(intent.id())?;
    }

    // 2. Orders the bank accepted while the last run could not note it any
    //    more (it ended between the bank's answer and its own bookkeeping).
    let accepted: Vec<_> = access.accepted_orders().to_vec();
    for intent in accepted {
        ui.show(&format!("The order {} was accepted by the bank.", payment(intent.reference())));
        // Only after the application has stored that fact in its own data.
        access.acknowledge(intent.id())?;
    }

    // 3. A challenge the user has not answered yet. It is in the store from
    //    before it was shown until its answer goes out.
    if let Some(pending) = access.pending_challenge() {
        ui.show(&format!(
            "The order {} ({:?}) is waiting for the user.",
            payment(pending.reference().as_ref()),
            pending.kind()
        ));
    }
    // A payment the application had begun and that is in none of the three
    // was not executed: never sent, declined or cancelled.
    Ok(access)
}

/// The application's own name of an order: the reference it gave the
/// operation (`CreditTransfer::with_reference`, examples/transfer.rs).
fn payment(reference: Option<&OrderRef>) -> &str {
    reference.map_or("without a reference", OrderRef::as_str)
}

/// Continues the transfer that was waiting for an approval when the last
/// run ended.
fn resume_transfer<T: Transport, S: Store>(
    access: &mut Access<T, S>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<(), AppError> {
    let Some(pending) = access.pending_challenge() else { return Ok(()) };
    if pending.kind() != OperationKind::CreditTransfer {
        return Ok(());
    }
    let reference = pending.reference(); // the application's name of the order
    let Ok(challenge) = pending.downcast::<CreditTransfer>() else {
        // Written by a newer version, or damaged: the order behind it is
        // never authorised, so dropping the challenge is safe.
        access.discard_challenge()?;
        return Ok(());
    };
    let resume = match challenge {
        Challenge::Decoupled(challenge) => challenge.poll(),
        // A TAN or payee challenge is shown again; see examples/challenges.rs.
        other => other.cancel(),
    };
    match access.resume(credentials, resume) {
        Ok(Step::Done(receipt)) => {
            access.end(credentials)?;
            ui.show_receipt(receipt.value(), receipt.feedback());
            // The receipt is valid even if the store could not be written.
            if receipt.diagnostics().iter().any(|diagnostic| matches!(diagnostic, Diagnostic::NotSaved(_))) {
                ui.show("could not save; will try again");
            }
            // The application has booked this order: the record need not keep it.
            let accepted = access.accepted_orders().iter().find(|order| order.reference() == reference.as_ref());
            if let Some(id) = accepted.map(|order| order.id()) {
                access.acknowledge(id)?;
            }
        }
        Ok(Step::Challenge(challenge)) => match challenge.not_sent() {
            // The answer did not leave the machine (no connection, or the
            // store could not record the intent first). Nothing is lost:
            // the same challenge is answered again.
            Some(reason) => ui.show(&format!("nothing was sent: {reason}")),
            // Still waiting: the new challenge is already in the store.
            None => ui.show("not approved yet"),
        },
        // The bank no longer knew the dialog and nothing was authorised.
        Err(Error::DialogGone(_)) => ui.offer_resubmit(),
        // The order may or may not have been executed. It is now listed in
        // `orders_in_doubt`, in this run and in every later one.
        Err(Error::InDoubt(_)) => ui.show("check the account before trying again"),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn run(ui: &Ui, store: &MemoryStore, bank: &MockBank) -> Result<(), AppError> {
    let mut access = start(bank.clone(), store.clone(), ui)?;
    let credentials = Credentials::from(ui.pin());

    // Choices on the state need no I/O; `save` writes them now instead of
    // at the next answer of the bank.
    access.save()?;

    resume_transfer(&mut access, &credentials, ui)?;

    // After any call: is the store behind what the access knows?
    if let Some(failure) = access.unsaved() {
        ui.show(&format!("not saved yet: {failure}"));
        access.save()?;
    }
    Ok(())
}

/// The first run: the first-time setup (examples/setup.rs), then a
/// transfer that waits for the approval when the run ends. The store holds
/// the state and the challenge without the application doing anything.
fn first_run(ui: &Ui, store: &MemoryStore, bank: &MockBank) -> Result<(), AppError> {
    let mut access = start(bank.clone(), store.clone(), ui)?;
    let credentials = Credentials::from(ui.pin());
    let Step::Done(_) = access.synchronize(&credentials)? else {
        return Err("the synchronisation needs no TAN here; examples/setup.rs answers one".into());
    };
    let method = ui.choose_tan_method(access.state().tan_methods()).ok_or("no TAN method available")?;
    access.select_tan_method(method)?;
    let account = access.state().user().and_then(|user| user.accounts().first()).ok_or("not set up")?.clone();
    let accepted = access.state().bank().ok_or("not set up")?.sepa_descriptors();
    let transfer = pain001::Transfer {
        creditor_name: "Max Mustermann",
        creditor_iban: fixtures::PAYEE_IBAN,
        cents: 1_250,
        purpose: "Rechnung 42",
    };
    let order = CreditTransfer::new(&account, pain001::credit_transfer(&transfer, accepted)?)
        .with_reference(OrderRef::new("payment-000042")?);
    let Step::Done(_) = access.open(&credentials)? else {
        return Err("login challenge: see examples/setup.rs".into());
    };
    if let Step::Challenge(Challenge::Decoupled(challenge)) = access.execute(&credentials, order)? {
        ui.show_approval_request(challenge.prompt());
    }
    ui.show("(the run ends)");
    Ok(())
}

fn main() {
    // Three runs of the application on the same store; the user approves
    // the transfer between the second and the third.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "SecureGo plus").approve_after_polls(1);
    let bank = MockBank::new(Scenario::new().tan_method(method));
    let store = MemoryStore::default();
    if let Err(error) = first_run(&Ui, &store, &bank) {
        println!("run 1 stopped: {error}");
        std::process::exit(1);
    }
    for run_number in 2..=3 {
        if let Err(error) = run(&Ui, &store, &bank) {
            println!("run {run_number} stopped: {error}");
            std::process::exit(1);
        }
    }
}
