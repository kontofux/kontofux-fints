//! Trusted payees: the list, and a payee added to it after the user saw
//! what that means, blocking (docs/GUIDE.md, "Trusted payees"). Runs offline
//! against the mock bank.

mod support;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::{Availability, Credentials, Error, Service, Step, TrustedPayeeDetails};
use kontofux_fints_testkit::bank::{MockTrustedPayee, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Ui};

fn run(ui: &Ui) -> Result<(), AppError> {
    let savings = MockTrustedPayee::new("T-1", fixtures::HOLDER, fixtures::iban(fixtures::SECOND_IBAN));
    let mock = support::demo_bank(Scenario::new().trusted_payee(savings.called("Savings")));
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect(&mut bank, &credentials, ui)?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;

    let offered = bank.capabilities().service(Service::AddTrustedPayee, None);
    if !matches!(offered, Availability::Offered { .. }) {
        return Err("the bank keeps no trusted payees over FinTS".into());
    }
    let mut step = bank.trusted_payees(&credentials, &account)?;
    let entries = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => step = bank.resume(&credentials, ui.answer(challenge))?,
        }
    };
    for entry in &entries {
        ui.show(&format!("trusted: {:?} {:?}", entry.entry_name(), entry.name()));
    }

    let landlord = TrustedPayeeDetails::new("Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN)).called("Rent");
    let order = bank.prepare_add_trusted_payee(&account, &landlord, None)?;
    if let Some(details) = order.summary().trusted_payee().and_then(|trusted| trusted.details()) {
        ui.show(&format!("{} {}", details.name(), details.iban().as_str()));
        ui.show("payments to this account may then need no TAN");
    }
    if !ui.confirm("trust this payee?") {
        return Ok(());
    }
    let mut step = bank.submit(&credentials, order)?;
    let receipt = loop {
        match step {
            Step::Done(reply) => break reply,
            Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)) {
                Err(Error::InDoubt(_)) => return Err("read the list before trying again".into()),
                next => step = next?,
            },
        }
    };
    ui.show("trusted");
    if let Some(id) = receipt.intent() {
        bank.acknowledge(id)?;
    }
    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("the trusted payees stay as they are: {error}");
        std::process::exit(1);
    }
}
