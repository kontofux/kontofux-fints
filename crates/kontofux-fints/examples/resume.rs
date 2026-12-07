//! Resuming a pending operation after a restart, asynchronous
//! (docs/ARCHITECTURE.md §18.4). Runs offline against the mock bank: a
//! first process submits a transfer and ends while it waits for the
//! approval; a second one resumes it from the stored bytes.

mod support;

use kontofux_fints::Error;
use kontofux_fints::client::Access;
use kontofux_fints::op::CreditTransfer;
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Scenario};
use kontofux_fints_testkit::fixtures;
use support::formats::pain001;
use support::{AppError, Store, Ui};

/// A new process: nothing but stored bytes and the user's PIN.
async fn run(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(&store.load_state()?)?;
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());

    match Challenge::<CreditTransfer>::from_bytes(&store.load_pending()?)? {
        Challenge::Decoupled(c) => match access.resume(&credentials, c.poll()).await {
            Ok(Step::Done(receipt)) => {
                store.clear_pending()?;
                access.end(&credentials).await?;
                ui.show_receipt(receipt.value(), receipt.feedback());
            }
            // Still waiting for the approval: keep the new challenge.
            Ok(Step::Challenge(c)) => store.save_pending(&c.to_bytes())?,
            // The bank forgot the dialog; the user may have approved all the same.
            Err(Error::InDoubt(_)) => {
                store.clear_pending()?;
                ui.show("check the account before submitting again");
            }
            Err(error) => return Err(error.into()),
        },
        // The prompt is part of the stored bytes: show it again and go on as in examples/transfer.rs.
        other => ui.show(&format!("pending: {other:?}")),
    }
    Ok(())
}

/// The process before the restart: it submits a transfer as
/// examples/transfer.rs does, keeps the approval request and ends.
async fn submit_and_stop(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(&store.load_state()?)?;
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());
    let account = access.state().user().and_then(|user| user.accounts().first()).ok_or("not set up")?.clone();
    let accepted = access.state().bank().ok_or("not set up")?.sepa_descriptors();
    let transfer = pain001::Transfer {
        creditor_name: "Max Mustermann",
        creditor_iban: fixtures::PAYEE_IBAN,
        cents: 1_250,
        purpose: "Rechnung 42",
    };
    let document = pain001::credit_transfer(&transfer, accepted)?;
    let Step::Done(_) = access.open(&credentials).await? else {
        return Err("login challenge: see examples/setup.rs".into());
    };
    let Step::Challenge(Challenge::Decoupled(c)) =
        access.execute(&credentials, CreditTransfer::new(&account, document)).await?
    else {
        return Err("the bank asks for an approval in its app".into());
    };
    store.save_pending(&c.to_bytes())?;
    ui.show_approval_request(c.prompt());
    store.save_state(&access.state().to_bytes())?;
    ui.show("(the process ends)");
    Ok(())
}

fn main() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "SecureGo plus");
    let (bank, store) = (MockBank::new(Scenario::new().tan_method(method)), Store::default());
    // The state the first-time setup stored (examples/setup.rs).
    let stored = support::set_up_state(&bank).and_then(|state| store.save_state(&state));
    let before = stored.and_then(|()| support::block_on(submit_and_stop(&Ui, &store, bank.clone())));
    if let Err(error) = before.and_then(|()| support::block_on(run(&Ui, &store, bank))) {
        println!("resume stopped: {error}");
        std::process::exit(1);
    }
}
