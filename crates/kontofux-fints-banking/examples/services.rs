//! The PIN change and the protocol library's operations in the facade's
//! dialog, blocking (docs/GUIDE.md, "Electronic statements and the PIN").
//! Runs offline against the mock bank.

mod support;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::ops::Balance;
use kontofux_fints_banking::{Credentials, Error, Step};
use kontofux_fints_testkit::bank::Scenario;
use support::{AppError, Ui};

fn run(ui: &Ui) -> Result<(), AppError> {
    let mock = support::demo_bank(Scenario::new());
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect(&mut bank, &credentials, ui)?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;

    // Any operation of the protocol library runs in the facade's dialog;
    // its challenges go to `resume_execute`.
    let mut step = bank.execute(&credentials, Balance::of(&account))?;
    let balances = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => step = bank.resume_execute(&credentials, ui.answer(challenge))?,
        }
    };
    ui.show(&format!("booked: {}", balances.booked().amount()));

    // The PIN change ends the dialog with the new PIN and returns the
    // credentials to use from now on. Keep a copy of the new PIN until it
    // is settled.
    let mut step = bank.change_pin(&credentials, ui.new_pin())?;
    let new_credentials = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)) {
                Ok(next) => step = next,
                Err(Error::InDoubt(_)) => {
                    ui.show("the bank may or may not have the new PIN: try the new one first");
                    return Ok(());
                }
                Err(other) => return Err(other.into()),
            },
        }
    };
    ui.show("PIN changed; logging in with the new one");
    if let Step::Done(_) = bank.login(&new_credentials)? {
        bank.logout(&new_credentials)?;
    }
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("services stopped: {error}");
        std::process::exit(1);
    }
}
