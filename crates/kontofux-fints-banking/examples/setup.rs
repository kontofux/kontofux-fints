//! First-time setup of a bank access, starting from what the user knows:
//! the bank's name or Bankleitzahl and the login (docs/GUIDE.md, "Setup").
//!
//! Needs the feature `directory`. Runs offline against the mock bank.

mod support;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::directory::{self, Directory};
use kontofux_fints_banking::{Credentials, Step, UserId};
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use support::{AppError, Ui};

fn run(ui: &Ui) -> Result<(), AppError> {
    // 1. Which bank? The directory turns a Bankleitzahl, a BIC or a name
    //    into the bank and the address of its FinTS access. A real
    //    application uses `Directory::embedded()` and `endpoint`; this
    //    example uses the sample of banks that do not exist, which only
    //    `sample_endpoint` accepts.
    let directory = Directory::sample();
    ui.show(&format!("bank data of {}", directory.info().date()));
    let endpoint = directory::sample_endpoint(&directory, "000 000 01")?;
    // The directory suggests; the user confirms (and may correct the address).
    if !ui.confirm(&format!("{} at {}?", endpoint.name, endpoint.url)) {
        return Ok(());
    }

    // 2. Setup and transport take explicit values. A real application:
    //    `HttpsTransport::new(&endpoint.url)?` of kontofux-fints-http.
    let mock = MockBank::new(Scenario::new().bank(endpoint.bank.clone()).user(UserId::new("example-user")?));
    let setup = support::setup(endpoint.bank, "example-user")?;
    let mut bank = Bank::builder(setup, mock.clone()).clock(support::demo_clock()).build();

    // 3. Synchronise once: system id, parameter data, TAN methods.
    let credentials = Credentials::from(ui.pin());
    let mut step = bank.synchronize(&credentials)?;
    while let Step::Challenge(challenge) = step {
        step = bank.resume(&credentials, ui.answer(challenge))?;
    }

    // 4. The user chooses how to authorise. No I/O. A bank without strong
    //    authentication over FinTS (one-step, ING) needs no method.
    if bank.tan_method_required() {
        let method = bank.tan_methods().first().ok_or("the bank allows no TAN method")?;
        ui.show(&format!("using {}", method.name()));
        bank.select_tan_method(method.id())?;
    }

    // 5. Keep the state: `state_bytes()` when `state_changed()`, or build
    //    the bank with a store (`.store(FileStore::open(dir)?).load()?`).
    if bank.state_changed() {
        ui.show(&format!("{} bytes of state to keep", bank.state_bytes().len()));
    }

    // 6. The first login. Show what the bank says to the user.
    if let Step::Done(reply) = bank.login(&credentials)? {
        reply.bank_messages().iter().for_each(|message| ui.show(&format!("{}: {}", message.subject(), message.text())));
    }
    ui.show(&format!("{} account(s)", bank.known_accounts().len()));
    bank.logout(&credentials)?;
    Ok(())
}

fn main() {
    if let Err(error) = run(&Ui) {
        println!("setup stopped: {error}");
        std::process::exit(1);
    }
}
