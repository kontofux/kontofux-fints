//! Stand-ins for what an application supplies: a user interface that
//! answers at once, and the bank. None of this is library code.
//!
//! The bank is the mock bank of `kontofux-fints-testkit`, so that every
//! example runs its whole flow offline and prints what happened. A real
//! application passes the HTTPS transport of `kontofux-fints-http`
//! (`HttpsTransport::new(&endpoint.url)?`) where the examples pass
//! `mock.clone()`, and keeps its record in the file store of
//! `kontofux-fints-store-fs` (`.store(FileStore::open(dir)?).load()?`).

// Every example uses a different part of this module.
#![allow(dead_code)]

use std::error::Error;
use std::future::Future;
use std::task::{Context, Poll, Waker};

use kontofux_fints_banking::ops::Operation;
use kontofux_fints_banking::{
    BankCode, Challenge, Credentials, PayeeStatus, Pin, Product, ProductId, Resume, Setup, Step, Tan, UserId, blocking,
    client,
};
use kontofux_fints_testkit::bank::{MockAccount, MockBalance, MockBank, MockStatement, Scenario, Transaction};
use kontofux_fints_testkit::env::FixedClock;
use kontofux_fints_testkit::fixtures;

/// The error type of the example applications.
pub type AppError = Box<dyn Error>;

/// The application's product registration. A real application has its own
/// from Die Deutsche Kreditwirtschaft.
const MY_REGISTRATION: &str = "EXAMPLE-NOT-REGISTERED";

/// The setup of the user `login` at `bank`.
pub fn setup(bank: BankCode, login: &str) -> Result<Setup, AppError> {
    Ok(Setup::builder(bank, UserId::new(login)?)
        .product(Product::new(ProductId::new(MY_REGISTRATION)?, "1.0")?)
        .build()?)
}

/// A mock bank with an account, a balance and a statement: the stand-in
/// for a real bank behind an HTTPS transport.
pub fn demo_bank(scenario: Scenario) -> MockBank {
    let iban = fixtures::iban(fixtures::IBAN);
    let scenario = scenario
        .accounts(vec![MockAccount::new(iban.clone(), "Max Mustermann").product_name("Girokonto")])
        .balance(MockBalance::new(iban.clone(), fixtures::euros(123_456), fixtures::date(1, 2)))
        .statement(MockStatement::mt940(iban, fixtures::statement_pages(2)))
        .not_offered(Transaction::StatementCamt);
    MockBank::new(scenario)
}

/// The day of the mock bank's data (2026-01-02), for a reproducible run.
/// An application keeps the system clock: it builds without `.clock(..)`.
pub fn demo_clock() -> FixedClock {
    FixedClock::default()
}

/// The setup the mock bank answers to.
pub fn demo_setup(mock: &MockBank) -> Setup {
    mock.setup()
}

/// Synchronises the access and logs in, answering challenges as the user
/// would: the setup of `banking-setup`, short.
pub fn connect(bank: &mut blocking::Bank<MockBank>, credentials: &Credentials, ui: &Ui) -> Result<(), AppError> {
    let mut step = bank.synchronize(credentials)?;
    while let Step::Challenge(challenge) = step {
        step = bank.resume(credentials, ui.answer(challenge))?;
    }
    let mut step = bank.login(credentials)?;
    while let Step::Challenge(challenge) = step {
        step = bank.resume(credentials, ui.answer(challenge))?;
    }
    Ok(())
}

/// [`connect`] for the async facade.
pub async fn connect_async(
    bank: &mut client::Bank<MockBank>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<(), AppError> {
    let mut step = bank.synchronize(credentials).await?;
    while let Step::Challenge(challenge) = step {
        step = bank.resume(credentials, ui.answer(challenge)).await?;
    }
    let mut step = bank.login(credentials).await?;
    while let Step::Challenge(challenge) = step {
        step = bank.resume(credentials, ui.answer(challenge)).await?;
    }
    Ok(())
}

/// A user interface that prints and answers every question at once.
pub struct Ui;

impl Ui {
    pub fn pin(&self) -> Pin {
        Pin::new(String::from(fixtures::PIN))
    }

    pub fn show(&self, text: &str) {
        println!("{text}");
    }

    /// The new PIN the user chose (typed twice, checked by the application).
    pub fn new_pin(&self) -> Pin {
        fixtures::new_pin()
    }

    /// Hands a document to the user, for example to save it.
    pub fn save(&self, name: &str, document: &[u8]) {
        println!("{name}: {} bytes", document.len());
    }

    pub fn confirm(&self, question: &str) -> bool {
        println!("{question} (yes)");
        true
    }

    /// The TAN the user types.
    fn tan(&self) -> Tan {
        fixtures::tan()
    }

    /// Shows a challenge and returns the user's reaction. The full version,
    /// with flicker codes, images and waiting, is in the protocol library's
    /// example `challenges`.
    pub fn answer<O: Operation>(&self, challenge: Challenge<O>) -> Resume<O> {
        match challenge {
            Challenge::Tan(challenge) => {
                println!("bank: {}", challenge.prompt().text());
                challenge.answer(self.tan())
            }
            Challenge::Decoupled(challenge) => {
                println!("bank: {}", challenge.prompt().text());
                challenge.poll()
            }
            Challenge::Payee(challenge) if matches!(challenge.check().status(), PayeeStatus::Pending { .. }) => {
                challenge.poll()
            }
            Challenge::Payee(challenge) => {
                println!("payee check: {:?}", challenge.check().status());
                if let Some(notice) = challenge.check().notice() {
                    println!("bank: {notice}");
                }
                challenge.confirm()
            }
            other => other.cancel(),
        }
    }
}

/// A minimal executor: polls one future on the current thread.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::yield_now();
    }
}
