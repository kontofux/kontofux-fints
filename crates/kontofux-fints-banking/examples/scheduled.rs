//! An instant payment with its status, a scheduled transfer that is listed
//! and deleted again, and a standing order, blocking (docs/GUIDE.md,
//! "Paying"). Runs offline against the mock bank.

mod support;

use kontofux_fints_banking::blocking::{Bank, Store, Transport};
use kontofux_fints_banking::ops::StandingOrderSchedule;
use kontofux_fints_banking::{Amount, Credentials, Error, Iban, NotOffered, Reply, Request, Speed, Step, Transfer};
use kontofux_fints_testkit::bank::{InstantOutcome, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Ui};

/// Answers challenges until the call is done.
fn finish<T: Transport, S: Store, O: Request>(
    bank: &mut Bank<T, S>,
    credentials: &Credentials,
    ui: &Ui,
    mut step: Step<Reply<O::Value>, O>,
) -> Result<Reply<O::Value>, Error> {
    loop {
        match step {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(challenge) => step = bank.resume(credentials, ui.answer(challenge))?,
        }
    }
}

fn run(ui: &Ui) -> Result<(), AppError> {
    let mock = support::demo_bank(Scenario::new().instant_outcome(InstantOutcome::Pending { queries: 1 }));
    let mut bank = Bank::builder(support::demo_setup(&mock), mock.clone()).clock(support::demo_clock()).build();
    let credentials = Credentials::from(ui.pin());
    support::connect(&mut bank, &credentials, ui)?;
    let account = bank.known_accounts().first().cloned().ok_or("the user has no account")?;
    let rent = Transfer::new("Hausverwaltung Muster", Iban::parse("DE02120300000000202051")?, Amount::eur("750.00")?)
        .purpose("Miete");

    // Within seconds. The receipt says whether the payment is final;
    // otherwise ask the bank (HKIPS).
    let order = bank.prepare_transfer(&account, &rent, Speed::Instant)?;
    let submitted = bank.submit(&credentials, order)?;
    let receipt = finish(&mut bank, &credentials, ui, submitted)?;
    if let (Some(order_id), false) =
        (receipt.value().order_id(), receipt.value().status().is_some_and(|status| status.is_final()))
    {
        let status = bank.instant_status(&credentials, &account, order_id)?;
        let status = finish(&mut bank, &credentials, ui, status)?;
        ui.show(&format!("instant payment: {:?}", status.value().status()));
    }

    // On a later day, within the bank's lead days (`Error::DateOutOfRange`
    // says which days the bank accepts).
    let order = match bank.prepare_scheduled_transfer(&account, &rent, fixtures::date(2, 1)) {
        Err(Error::DateOutOfRange { earliest, latest }) => {
            return Err(format!("the bank accepts dates from {earliest} to {latest:?}").into());
        }
        other => other?,
    };
    let submitted = bank.submit(&credentials, order)?;
    finish(&mut bank, &credentials, ui, submitted)?;
    // What the bank holds can be listed, changed and deleted.
    let listed = bank.scheduled_transfers(&credentials, &account)?;
    let listed = finish(&mut bank, &credentials, ui, listed)?;
    for pending in listed.value() {
        // What the bank holds, read from the document it lists it with.
        if let Some(payment) = pending.payment() {
            ui.show(&format!("{} to {} on {:?}", payment.amount(), payment.name(), pending.execution_date()));
        }
        // A deletion is an order like any other: prepared, reviewed, submitted.
        let deletion = bank.prepare_delete_scheduled(pending.order(), None)?;
        let deleted = bank.submit(&credentials, deletion)?;
        finish(&mut bank, &credentials, ui, deleted)?;
    }

    // Every month on the first, from February.
    let monthly = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1)?;
    let order = bank.prepare_standing_order(&account, &rent, monthly)?;
    let submitted = bank.submit(&credentials, order)?;
    finish(&mut bank, &credentials, ui, submitted)?;

    // A list nobody asked for, as with a synchronisation in the background:
    // never a TAN, never a message on the user's phone.
    match bank.standing_orders_without_tan(&credentials, &account) {
        Ok(reply) => ui.show(&format!("{} standing orders", reply.value().len())),
        // Only with a TAN or an approval: `standing_orders`, when the user
        // is there. What the application has of the list stays.
        Err(Error::NotOffered(NotOffered::AuthenticationRequired { .. })) => ui.show("standing orders: ask the user"),
        // Not at this bank, or not for this account.
        Err(Error::NotOffered(_)) => ui.show("no list of standing orders"),
        Err(error) => return Err(error.into()),
    }

    // Every accepted order stays in the record until the application has
    // taken note of it.
    let accepted: Vec<_> = bank.accepted_orders().iter().map(|order| order.id()).collect();
    ui.show(&format!("{} orders accepted", accepted.len()));
    for id in accepted {
        bank.acknowledge(id)?;
    }
    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("ordering stopped: {error}");
        std::process::exit(1);
    }
}
