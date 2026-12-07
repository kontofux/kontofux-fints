//! GUIDE "After a restart" and ARCHITECTURE §18.5: the blocking driver
//! with a store.

use kontofux_fints::Error;
use kontofux_fints::blocking;
use kontofux_fints::feedback::Diagnostic;
use kontofux_fints::op::{CreditTransfer, OperationKind};
use kontofux_fints::sca::{Challenge, Step};
use kontofux_fints::types::OrderRef;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Scenario};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use super::AppError;
use super::blocking::{answer, login};
use crate::support::ui::Ui;

// --- GUIDE "After a restart" / ARCHITECTURE §18.5 (blocking, with a store) ---

fn payment(reference: Option<&OrderRef>) -> &str {
    reference.map_or("without a reference", OrderRef::as_str)
}

/// Start of every run: load the access and look at what the last run left.
fn start(bank: &MockBank, store: MemoryStore, ui: &Ui) -> Result<blocking::Access<MockBank, MemoryStore>, AppError> {
    let mut access = blocking::Access::builder(bank.setup(), bank.clone())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .store(store)
        .load()?;

    let in_doubt: Vec<_> = access.orders_in_doubt().to_vec();
    for intent in in_doubt {
        let order = intent.order();
        ui.show(&format!(
            "The order {} ({:?}, {:?}) may or may not have been executed. Please check the account.",
            payment(intent.reference()),
            order.kind(),
            order.stage(),
        ));
        access.resolve(intent.id())?;
    }

    let accepted: Vec<_> = access.accepted_orders().to_vec();
    for intent in accepted {
        ui.show(&format!("The order {} was accepted by the bank.", payment(intent.reference())));
        access.acknowledge(intent.id())?;
    }

    if let Some(pending) = access.pending_challenge() {
        ui.show(&format!(
            "The order {} ({:?}) is waiting for the user.",
            payment(pending.reference().as_ref()),
            pending.kind()
        ));
    }
    Ok(access)
}

/// Continues the transfer that was waiting for an approval when the last
/// run ended.
fn resume_transfer(access: &mut blocking::Access<MockBank, MemoryStore>, ui: &Ui) -> Result<(), AppError> {
    let credentials = ui.credentials();
    let Some(pending) = access.pending_challenge() else { return Ok(()) };
    if pending.kind() != OperationKind::CreditTransfer {
        return Ok(());
    }
    let Ok(challenge) = pending.downcast::<CreditTransfer>() else {
        access.discard_challenge()?;
        return Ok(());
    };
    let resume = match challenge {
        Challenge::Decoupled(challenge) => challenge.poll(),
        other => other.cancel(),
    };
    match access.resume(&credentials, resume) {
        Ok(Step::Done(receipt)) => {
            access.end(&credentials)?;
            if receipt.diagnostics().iter().any(|diagnostic| matches!(diagnostic, Diagnostic::NotSaved(_))) {
                ui.show("could not save; will try again");
            }
            // The application books the transfer, then acknowledges exactly
            // this order: the record entry the reply names.
            if let Some(id) = receipt.intent() {
                access.acknowledge(id)?;
            }
            ui.show("transferred");
        }
        Ok(Step::Challenge(challenge)) => match challenge.not_sent() {
            Some(reason) => ui.show(&format!("nothing was sent: {reason}")),
            None => ui.show("not approved yet"),
        },
        Err(Error::DialogGone(_)) => ui.show("offer to submit again"),
        Err(Error::InDoubt(_)) => ui.show("check the account before trying again"),
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[test]
fn guide_store_start_of_a_run_and_resume() -> Result<(), AppError> {
    let ui = Ui::new();
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let bank = MockBank::new(Scenario::new().tan_method(method));
    let store = MemoryStore::new();

    // The last run: set up, then a transfer that waits for the approval.
    {
        let mut access = start(&bank, store.clone(), &ui)?;
        let credentials = ui.credentials();
        if let Step::Challenge(challenge) = access.synchronize(&credentials)? {
            access.resume(&credentials, answer(&ui, challenge))?.into_done().map_err(|_| "challenge")?;
        }
        login(&mut access, &ui)?;
        let order = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"))
            .with_reference(OrderRef::new("payment-000042")?);
        let challenge = access.execute(&credentials, order)?;
        assert!(matches!(challenge, Step::Challenge(Challenge::Decoupled(_))));
    }

    // This run: the pending challenge is found, polled, stored again, then done.
    let mut access = start(&bank, store.clone(), &ui)?;
    assert!(ui.has_shown("The order payment-000042 (CreditTransfer) is waiting for the user."));
    resume_transfer(&mut access, &ui)?;
    assert!(ui.has_shown("not approved yet"));
    drop(access);

    let mut access = start(&bank, store, &ui)?;
    resume_transfer(&mut access, &ui)?;
    assert!(ui.has_shown("transferred"));
    assert!(access.pending_challenge().is_none() && access.accepted_orders().is_empty());
    assert!(access.unsaved().is_none());
    Ok(())
}
