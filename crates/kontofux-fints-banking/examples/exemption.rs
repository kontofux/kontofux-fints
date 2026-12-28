//! Exemption orders: the list with what was used of them, and a new amount
//! after the user saw everything that is declared, blocking (docs/GUIDE.md,
//! "Exemption orders"). Runs offline against the mock bank.

mod support;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::{
    Amount, Availability, Credentials, Date, Error, ExemptionKind, ExemptionOrderDetails, Service, Step,
};
use kontofux_fints_testkit::bank::{MockExemptionOrder, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Ui};

fn run(ui: &Ui) -> Result<(), AppError> {
    let held = MockExemptionOrder::new("F-1", fixtures::euros(50_000), fixtures::date(1, 1));
    let held = held.until(fixtures::date(12, 31));
    let mock = support::demo_bank(Scenario::new().exemption_order(held.used(fixtures::euros(12_550))));
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect(&mut bank, &credentials, ui)?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;

    let offered = bank.capabilities().service(Service::ChangeExemptionOrder, None);
    if !matches!(offered, Availability::Offered { .. }) {
        return Err("the bank changes no exemption orders over FinTS".into());
    }
    let mut step = bank.exemption_orders(&credentials, &[2026])?;
    let orders = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => step = bank.resume(&credentials, ui.answer(challenge))?,
        }
    };
    for order in &orders {
        ui.show(&format!("{} to {:?}: {:?}", order.valid_from(), order.valid_to(), order.amount()));
    }
    let order = orders.iter().find(|order| order.kind() == ExemptionKind::Order).ok_or("no exemption order")?;

    // The user enters a new amount. A change replaces the amount, the period
    // and the status, so what stays is carried over; the bank need not have
    // listed the status.
    let amount = Amount::eur("800")?;
    if order.used().is_some_and(|used| amount.value < used.value) {
        return Err("more than this was already used".into());
    }
    let status = order.marital_status().ok_or("ask the user for the marital status")?;
    let mut details = ExemptionOrderDetails::new(amount, order.valid_from(), status);
    if let Some(end) = order.valid_to() {
        details = details.until(end);
    }
    if status.is_joint() && ui.confirm("do you act with your partner's agreement?") {
        details = details.with_partner_consent();
    }
    let order = bank.prepare_change_exemption_order(&account, order, &details, None)?;
    let shown = order.summary().exemption_order().ok_or("no exemption order")?;
    let until = |end: Option<Date>| end.map_or("revoked".to_owned(), |date| date.to_string());
    if let Some(old) = shown.order() {
        let (amount, from, status) = (old.amount(), old.valid_from(), old.marital_status());
        ui.show(&format!("so far: {amount:?} a year from {from} until {}, {status:?}", until(old.valid_to())));
    }
    if let Some(new) = shown.details() {
        let (amount, from, status) = (new.amount(), new.valid_from(), new.marital_status());
        ui.show(&format!("from now on: {amount:?} a year from {from} until {}, {status:?}", until(new.valid_to())));
    }
    if shown.partner_consent() {
        ui.show("you declare that your partner agrees");
    }
    ui.show("all exemption orders at all banks together must keep to your allowance");
    if !ui.confirm("submit this exemption order?") {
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
    ui.show("changed");
    if let Some(id) = receipt.intent() {
        bank.acknowledge(id)?;
    }
    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("the exemption orders stay as they are: {error}");
        std::process::exit(1);
    }
}
