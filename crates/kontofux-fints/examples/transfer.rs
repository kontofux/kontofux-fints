//! A SEPA transfer with strong customer authentication, decoupled approval
//! and Verification of Payee, asynchronous (docs/ARCHITECTURE.md §18.3).
//! Runs offline against the mock bank: the payee's name does not match, the
//! user authorises all the same and approves in the banking app.

mod support;

use kontofux_fints::client::Access;
use kontofux_fints::op::CreditTransfer;
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::OrderRef;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, PayeeOutcome, Scenario};
use kontofux_fints_testkit::fixtures;
use support::formats::pain001;
use support::{AppError, Store, Ui, sleep};

async fn run(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(&store.load_state()?)?;
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());

    let not_set_up = "the access is not set up";
    let account = access.state().user().and_then(|user| user.accounts().first()).ok_or(not_set_up)?.clone();
    let accepted = access.state().bank().ok_or(not_set_up)?.sepa_descriptors();
    let transfer = pain001::Transfer {
        creditor_name: "Erika Mustermann",
        creditor_iban: "DE89370400440532013000",
        cents: 1_250,
        purpose: "Rechnung 42",
    };
    let document = pain001::credit_transfer(&transfer, accepted)?; // or any other source of a pain.001

    let Step::Done(_) = access.open(&credentials).await? else {
        return Err("login challenge: handled like the challenges below, see examples/setup.rs".into());
    };
    // The application's own name for this payment. It is never sent to the bank; it is how the
    // order is recognised again after a lost answer or a restart (examples/store.rs).
    let order = CreditTransfer::new(&account, document).with_reference(OrderRef::new("payment-000042")?);
    let mut step = access.execute(&credentials, order).await?;
    let receipt = loop {
        let resume = match step {
            Step::Done(reply) => break reply,
            Step::Challenge(Challenge::Payee(c)) => {
                // Name mismatch or no result: the user decides. The bank's notice must be shown unaltered.
                if ui.confirm_payee(c.check()).await { c.confirm() } else { c.cancel() }
            }
            Step::Challenge(Challenge::Decoupled(c)) => {
                store.save_pending(&c.to_bytes())?; // survives a crash or restart, see examples/resume.rs
                ui.show_approval_request(c.prompt()); // carries a matching payee result, if any
                sleep(c.prompt().wait()).await; // the application's timer, not the library's
                c.poll()
            }
            Step::Challenge(Challenge::Tan(c)) => {
                let tan = ui.ask_tan(c.prompt()).await;
                c.answer(tan)
            }
            Step::Challenge(other) => other.cancel(),
        };
        // A cancelled order ends as `Error::Cancelled`; an order that may have been executed
        // as `Error::InDoubt`: tell the user to check the account instead of sending again.
        step = access.resume(&credentials, resume).await?;
    };
    store.clear_pending()?;
    access.end(&credentials).await?;
    ui.show_receipt(receipt.value(), receipt.feedback());
    Ok(())
}

/// The bank: a decoupled method approved at the second status request, and
/// a payee check that finds another name on the account.
fn demo_bank() -> MockBank {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "SecureGo plus").approve_after_polls(1);
    let notice = "Der Name weicht ab. Bei Freigabe trotz Abweichung haftet die Bank nicht.";
    MockBank::new(Scenario::new().tan_method(method).payee_check(PayeeOutcome::NoMatch).payee_notice(notice))
}

fn main() {
    let (bank, store) = (demo_bank(), Store::default());
    // The state the first-time setup stored (examples/setup.rs).
    let stored = support::set_up_state(&bank).and_then(|state| store.save_state(&state));
    if let Err(error) = stored.and_then(|()| support::block_on(run(&Ui, &store, bank))) {
        println!("transfer stopped: {error}");
        std::process::exit(1);
    }
}
