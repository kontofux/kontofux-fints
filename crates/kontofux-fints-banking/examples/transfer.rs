//! A transfer from plain fields, asynchronous (docs/GUIDE.md, "Paying"):
//! prepared, shown, submitted, authorised, acknowledged. Runs offline
//! against the mock bank.

mod support;

use kontofux_fints_banking::client::Bank;
use kontofux_fints_banking::{Amount, Credentials, Error, Iban, Speed, Step, Transfer};
use kontofux_fints_testkit::bank::{PayeeOutcome, Scenario};
use support::{AppError, Ui};

async fn run(ui: &Ui) -> Result<(), AppError> {
    let payee_check = PayeeOutcome::CloseMatch { actual_name: "Müller und Söhne GmbH".to_owned() };
    let mock = support::demo_bank(Scenario::new().payee_check(payee_check));
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect_async(&mut bank, &credentials, ui).await?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;

    // Plain fields. The name is sent as written (umlauts and `&` are
    // allowed, and the payee check compares names); the purpose is
    // converted to the basic SEPA characters, visibly.
    let payee = Iban::parse("DE02 1203 0000 0000 2020 51")?;
    let transfer = Transfer::new("Müller & Söhne GmbH", payee, Amount::eur("12.50")?).purpose("Rechnung 42 für März");

    // Every check, nothing sent: show the user what will be sent.
    let order = match bank.prepare_transfer(&account, &transfer, Speed::Standard) {
        Ok(order) => order,
        Err(Error::Field(problem)) => return Err(format!("please correct the transfer: {problem}").into()),
        Err(other) => return Err(other.into()),
    };
    for conversion in order.conversions() {
        ui.show(&format!("{:?} is sent as \"{}\"", conversion.field(), conversion.sent()));
    }
    let total = order.summary().total().map(|total| total.to_string()).unwrap_or_default();
    let payee = order.summary().payments().first().map(|payment| payment.name()).unwrap_or_default();
    if !ui.confirm(&format!("transfer {total} to {payee}?")) {
        return Ok(());
    }

    // Submitted as prepared, then a chain of challenges: payee check, then
    // TAN or approval.
    let mut step = bank.submit(&credentials, order).await?;
    let receipt = loop {
        match step {
            Step::Done(receipt) => break receipt,
            Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)).await {
                Ok(next) => step = next,
                // The one outcome no software can settle. Do not submit again.
                Err(Error::InDoubt(_)) => {
                    ui.show("The connection broke. The transfer may or may not have been executed: check the account.");
                    return Ok(());
                }
                // The user declined; the dialog is still open.
                Err(Error::Cancelled) => {
                    ui.show("not transferred");
                    bank.logout(&credentials).await?;
                    return Ok(());
                }
                Err(other) => return Err(other.into()),
            },
        }
    };
    ui.show(&format!("accepted: {:?}", receipt.value().processing_reference()));
    // After the application stored the receipt: out of the record.
    if let Some(id) = receipt.intent() {
        bank.acknowledge(id).await?;
    }
    bank.logout(&credentials).await?;
    Ok(())
}

fn main() {
    if let Err(error) = support::block_on(run(&Ui)) {
        println!("transfer stopped: {error}");
        std::process::exit(1);
    }
}
