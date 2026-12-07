//! How an application shows each kind of challenge and answers it
//! (docs/GUIDE.md, "Challenges").
//!
//! The library hands over what the bank sent; drawing a flicker code,
//! decoding an image, waiting and asking are the application's part. This
//! example prints instead of drawing. Runs offline against the mock bank: a
//! transfer whose payee check finds a close match, authorised with a
//! photoTAN.

mod support;

use std::time::Duration;

use kontofux_fints::blocking::{Access, Store, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{CreditTransfer, Operation};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{
    Challenge, DecoupledChallenge, MatrixCode, PayeeChallenge, PayeeStatus, Resume, Step, TanChallenge,
};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::Tan;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, PayeeOutcome, Scenario};
use kontofux_fints_testkit::fixtures;
use support::formats::pain001;
use support::{AppError, Ui};

/// A TAN: show the bank's text unaltered, hand the challenge data to
/// whatever renders it, read the TAN.
fn answer_tan<O: Operation>(ui: &Ui, challenge: TanChallenge<O>) -> Resume<O> {
    let prompt = challenge.prompt();
    ui.show(prompt.text());
    if let Some(medium) = prompt.medium() {
        ui.show(&format!("use the TAN medium \"{medium}\""));
    }
    if let Some(hhd_uc) = prompt.hhd_uc() {
        match MatrixCode::decode(hhd_uc) {
            // photoTAN, QR-TAN: an image file. Untrusted input for the decoder.
            Some(code) => ui.show(&format!("image to display: {} ({} bytes)", code.mime_type(), code.image().len())),
            // chipTAN: the data from which the application derives the
            // flicker code (or the digits for manual entry).
            None => ui.show(&format!("flicker code data: {} bytes for the renderer", hhd_uc.len())),
        }
    }
    if let Some(check) = prompt.payee() {
        // A payee check that needs no confirmation of its own.
        ui.show(&format!("payee check: {:?}", check.status()));
    }
    let tan: Tan = ui.ask_tan_blocking(prompt);
    challenge.answer(tan)
}

/// Decoupled: show the instructions, wait as long as the bank asks, then
/// ask the bank whether the user approved.
fn answer_decoupled<O: Operation>(ui: &Ui, challenge: DecoupledChallenge<O>) -> Resume<O> {
    let prompt = challenge.prompt();
    ui.show_approval_request(prompt);
    if prompt.polls_left() == Some(0) {
        // The bank allows no further status request: asking again could
        // count as a wrong TAN. Give up instead.
        return challenge.cancel();
    }
    if prompt.wait_for_push() {
        ui.show("the bank will notify the banking app first");
    }
    // The application's timer, not the library's. A graphical application
    // returns to its main loop here and polls from a timeout.
    wait(prompt.wait());
    challenge.poll()
}

/// Verification of Payee: show the result and the bank's notice, let the
/// user decide. A result that is still being computed is asked for again.
fn answer_payee<O: Operation>(ui: &Ui, challenge: PayeeChallenge<O>) -> Resume<O> {
    let check = challenge.check();
    match check.status() {
        PayeeStatus::Pending { wait: delay } => {
            wait(*delay);
            return challenge.poll();
        }
        PayeeStatus::CloseMatch { actual_name: Some(name) } => {
            ui.show(&format!("the account belongs to \"{name}\""));
        }
        other => ui.show(&format!("payee check: {other:?}")),
    }
    // The notice must be shown unaltered before the user confirms.
    if ui.confirm_payee_blocking(check) { challenge.confirm() } else { challenge.cancel() }
}

fn wait(duration: Duration) {
    println!("(would wait {duration:?})");
}

/// One function for every operation: a challenge in, its answer out.
fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    if let Some(error) = challenge.not_sent() {
        // The previous answer never left the machine. Nothing is lost: say
        // so and answer again.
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

/// Runs an operation in the open dialog and answers challenges until it is done.
fn authorise<T: Transport, S: Store, O: Operation>(
    access: &mut Access<T, S>,
    credentials: &Credentials,
    ui: &Ui,
    op: O,
) -> Result<Reply<O::Output>, kontofux_fints::Error> {
    let mut step = access.execute(credentials, op)?;
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            // `Error::Cancelled` when the user declined; the dialog stays open.
            Step::Challenge(challenge) => step = access.resume(credentials, answer(ui, challenge))?,
        }
    }
}

/// A login can end in a challenge too. It is answered with the same
/// function; `resume` completes the login like any other call.
fn login<T: Transport, S: Store>(
    access: &mut Access<T, S>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<Reply<()>, kontofux_fints::Error> {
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

fn run(ui: &Ui, state: &[u8], bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(state)?;
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());
    login(&mut access, &credentials, ui)?;

    // Any order goes through the same loop.
    let account = access.state().user().and_then(|user| user.accounts().first()).ok_or("not set up")?.clone();
    let accepted = access.state().bank().ok_or("not set up")?.sepa_descriptors();
    let transfer = pain001::Transfer {
        creditor_name: "M. Mustermann",
        creditor_iban: fixtures::PAYEE_IBAN,
        cents: 1_250,
        purpose: "Rechnung 42",
    };
    let order = CreditTransfer::new(&account, pain001::credit_transfer(&transfer, accepted)?);
    let receipt = authorise(&mut access, &credentials, ui, order)?;
    ui.show_receipt(receipt.value(), receipt.feedback());
    access.end(&credentials)?;
    Ok(())
}

/// The bank: a photoTAN method and a payee check that knows the payee by a
/// slightly different name.
fn demo_bank() -> MockBank {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "photoTAN").image("image/png", b"\x89PNG stand-in");
    let payee = PayeeOutcome::CloseMatch { actual_name: fixtures::PAYEE.to_owned() };
    MockBank::new(Scenario::new().tan_method(method).payee_check(payee))
}

fn main() {
    let bank = demo_bank();
    // The state the first-time setup stored (examples/setup.rs).
    let state = support::set_up_state(&bank);
    if let Err(error) = state.and_then(|state| run(&Ui, &state, bank)) {
        println!("stopped: {error}");
        std::process::exit(1);
    }
}
