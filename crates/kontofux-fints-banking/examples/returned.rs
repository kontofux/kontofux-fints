//! Returning a direct debit: what the bank takes back, the return shown
//! with its price, and its outcome, blocking (docs/GUIDE.md, "Returning a
//! direct debit"). Runs offline against the mock bank.

mod support;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::{Credentials, Error, Period, ReturnReason, Step};
use kontofux_fints_testkit::bank::{MockReturnableDebit, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Ui};

fn run(ui: &Ui) -> Result<(), AppError> {
    let (own, creditor) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::PAYEE_IBAN));
    let (day, amount) = (fixtures::date(1, 2), fixtures::euros(4_990));
    let debit = MockReturnableDebit::new(own, "D-1", day, amount, "Sportverein Muster", creditor);
    let scenario = Scenario::new().returnable_debit(debit).debit_return_price(fixtures::euros(350));
    let mock = support::demo_bank(scenario);
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect(&mut bank, &credentials, ui)?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;

    let mut step = bank.returnable_debits(&credentials, &account, Period::all())?;
    let debits = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => step = bank.resume(&credentials, ui.answer(challenge))?,
        }
    };
    // The user picks one that was not returned yet.
    let debit = debits.iter().find(|debit| !debit.is_returned()).ok_or("nothing to return")?;

    let order = bank.prepare_debit_return(debit, Some(ReturnReason::Disputed), None)?;
    if let Some(returned) = order.summary().debit_return() {
        let (debit, price) = (returned.debit(), returned.price());
        ui.show(&format!("{} to {:?} on {}", debit.amount(), debit.creditor_name(), debit.booked()));
        ui.show(&format!("the bank charges {price:?}; the creditor usually pays a fee"));
    }
    if !ui.confirm("return this debit?") {
        return Ok(());
    }
    let mut step = bank.submit(&credentials, order)?;
    let receipt = loop {
        match step {
            Step::Done(reply) => break reply,
            Step::Challenge(challenge) => match bank.resume(&credentials, ui.answer(challenge)) {
                // The bank says why: too late, not returnable, not found.
                Err(Error::Rejected(rejection)) => {
                    rejection.feedback().errors().for_each(|reason| ui.show(&format!("bank: {reason}")));
                    return Ok(());
                }
                Err(Error::InDoubt(_)) => return Err("look at the account and the list before trying again".into()),
                next => step = next?,
            },
        }
    };
    ui.show("returned");
    if let Some(id) = receipt.intent() {
        bank.acknowledge(id)?;
    }
    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("returning stopped: {error}");
        std::process::exit(1);
    }
}
