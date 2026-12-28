//! A transfer to one of the accounts the bank keeps as recipients, usually
//! the user's own ("SEPA-Übertrag"), blocking (docs/GUIDE.md, "Paying").
//! Runs offline against the mock bank.

mod support;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::{Amount, Availability, Credentials, Error, Service, Step, TanNeed, Transfer};
use kontofux_fints_testkit::bank::{MockRecipientAccount, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Ui};

fn run(ui: &Ui) -> Result<(), AppError> {
    let (own, savings) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::SECOND_IBAN));
    let savings = MockRecipientAccount::new(own, savings, "Max Mustermann").product_name("Tagesgeld");
    let scenario = Scenario::new().recipient_account(savings).sca(Transaction::InternalTransfer, Sca::NotRequired);
    let mock = support::demo_bank(scenario);
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect(&mut bank, &credentials, ui)?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;

    // Whether the bank has such transfers for this account, and says that
    // they need no TAN.
    match bank.capabilities().service(Service::InternalTransfer, Some(&account)) {
        Availability::NotOffered => return Err("only ordinary transfers from this account".into()),
        Availability::Offered { tan: TanNeed::NotRequired } => ui.show("no TAN needed"),
        _ => {}
    }

    // The accounts the bank accepts, now: the list can change elsewhere.
    let mut step = bank.recipient_accounts(&credentials, &account)?;
    let recipients = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => step = bank.resume(&credentials, ui.answer(challenge))?,
        }
    };
    let savings = recipients.first().ok_or("the bank keeps no recipient for this account")?;
    let transfer = Transfer::to_recipient(savings, Amount::eur("200.00")?)?.purpose("Rücklage");

    // From here on an order like any other: shown, submitted, recorded.
    let order = bank.prepare_internal_transfer(&account, &transfer)?;
    let mut step = bank.submit(&credentials, order)?;
    let receipt = loop {
        match step {
            Step::Done(reply) => break reply,
            Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)) {
                Err(Error::InDoubt(_)) => return Err("check the account before trying again".into()),
                next => step = next?,
            },
        }
    };
    ui.show(&format!("accepted: {:?}", receipt.value().processing_reference()));
    if let Some(id) = receipt.intent() {
        bank.acknowledge(id)?;
    }
    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("transferring stopped: {error}");
        std::process::exit(1);
    }
}
