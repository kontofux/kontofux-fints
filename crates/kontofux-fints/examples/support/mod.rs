//! Stand-ins for everything an application supplies and the library knows
//! nothing about: user interface, storage, the bank and the companion crate
//! for payload formats. None of this is library code.
//!
//! The bank is the mock bank of `kontofux-fints-testkit`, so that every
//! example runs its whole flow offline and prints what happened. A real
//! application passes the HTTPS transport of `kontofux-fints-http`
//! (`HttpsTransport::new(&url)?`) where the examples pass the mock bank,
//! and keeps its record in its own database or the file store of
//! `kontofux-fints-store-fs`.

// Every example uses a different part of this module.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use kontofux_fints::feedback::{Feedback, FeedbackSet};
use kontofux_fints::op::{OrderReceipt, SecuritiesOrderReceipt, TanMedium};
use kontofux_fints::sca::{Credentials, DecoupledPrompt, PayeeCheck, Step, TanPrompt};
use kontofux_fints::setup::{AccessId, Product, Setup};
use kontofux_fints::state::TanMethod;
use kontofux_fints::store::{self, Durability, Generation, Record};
use kontofux_fints::types::{BankCode, Pin, ProductId, Tan, TanMediumName, TanMethodId, UserId};
use kontofux_fints_testkit::bank::MockBank;
use kontofux_fints_testkit::fixtures;

/// The error type of the example applications.
pub type AppError = Box<dyn Error>;

/// The configuration every example uses. A real application reads the bank
/// code and login from the user and has its own product registration; the
/// examples take the ones the mock bank knows.
pub fn setup() -> Result<Setup, AppError> {
    const MY_REGISTRATION: &str = "EXAMPLE-NOT-REGISTERED";
    let setup = Setup::builder(BankCode::germany(fixtures::BANK_CODE)?, UserId::new(fixtures::USER)?)
        .product(Product::new(ProductId::new(MY_REGISTRATION)?, "1.0")?)
        .build()?;
    Ok(setup)
}

/// What the first-time setup (`examples/setup.rs`) leaves for later runs:
/// the state of an access that is synchronised and has its TAN method.
pub fn set_up_state(bank: &MockBank) -> Result<Vec<u8>, AppError> {
    let mut access = kontofux_fints::blocking::Access::builder(setup()?, bank.clone()).build();
    let credentials = Credentials::from(Ui.pin());
    let Step::Done(_) = access.synchronize(&credentials)? else {
        return Err("the synchronisation needs no TAN here; examples/setup.rs answers one".into());
    };
    if access.state().selected_tan_method().is_none() && !access.state().uses_one_step() {
        let id = Ui.choose_tan_method(access.state().tan_methods()).ok_or("no TAN method available")?;
        access.select_tan_method(id)?;
    }
    Ok(access.state().to_bytes())
}

/// A user interface that prints and answers every question at once, as the
/// user of the mock bank would.
pub struct Ui;

impl Ui {
    pub fn pin(&self) -> Pin {
        Pin::new(String::from(fixtures::PIN))
    }

    pub fn choose_tan_method(&self, methods: &[TanMethod]) -> Option<TanMethodId> {
        methods.first().map(TanMethod::id)
    }

    pub fn choose_tan_medium(&self, media: &[TanMedium]) -> Option<TanMediumName> {
        media.iter().find(|medium| medium.is_active()).map(|medium| medium.name().clone())
    }

    pub async fn ask_tan(&self, prompt: &TanPrompt) -> Tan {
        self.ask_tan_blocking(prompt)
    }

    pub fn ask_tan_blocking(&self, prompt: &TanPrompt) -> Tan {
        println!("bank: {}", prompt.text());
        fixtures::tan()
    }

    pub async fn wait_for_approval(&self, prompt: &DecoupledPrompt) {
        self.show_approval_request(prompt);
    }

    pub fn show_approval_request(&self, prompt: &DecoupledPrompt) {
        println!("bank: {}", prompt.text());
    }

    pub async fn confirm_payee(&self, check: &PayeeCheck) -> bool {
        self.confirm_payee_blocking(check)
    }

    /// Shows the result of a payee check and the bank's notice; the user
    /// of the examples confirms.
    pub fn confirm_payee_blocking(&self, check: &PayeeCheck) -> bool {
        println!("payee check: {:?}", check.status());
        if let Some(notice) = check.notice() {
            println!("bank: {notice}");
        }
        println!("authorise all the same? (yes)");
        true
    }

    pub fn show_feedback(&self, feedback: &Feedback) {
        println!("bank: {feedback}");
    }

    pub fn show_receipt(&self, receipt: &OrderReceipt, feedback: &FeedbackSet) {
        println!("order accepted: {receipt:?}");
        feedback.iter().for_each(|feedback| self.show_feedback(feedback));
    }

    /// Shows why the bank holds a securities order back and its important
    /// information, and asks whether the user confirms the order; the user
    /// of the examples does.
    pub fn confirm_important_information(&self, receipt: &SecuritiesOrderReceipt) -> bool {
        if let Some(reason) = receipt.information() {
            println!("bank: {reason}");
        }
        receipt.important_information().iter().for_each(|notice| println!("bank: {}", notice.notice()));
        println!("confirm the order? (yes)");
        true
    }

    pub fn offer_resubmit(&self) {
        println!("the bank no longer knows the order; it was not executed and can be submitted again");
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
}

/// A store that keeps bytes in memory. A real application encrypts them and
/// writes them to its own storage.
#[derive(Default)]
pub struct Store {
    state: RefCell<Option<Vec<u8>>>,
    pending: RefCell<Option<Vec<u8>>>,
}

impl Store {
    pub fn save_state(&self, bytes: &[u8]) -> Result<(), AppError> {
        *self.state.borrow_mut() = Some(bytes.to_vec());
        Ok(())
    }

    pub fn load_state(&self) -> Result<Vec<u8>, AppError> {
        self.state.borrow().clone().ok_or_else(|| "no state stored".into())
    }

    pub fn save_pending(&self, bytes: &[u8]) -> Result<(), AppError> {
        *self.pending.borrow_mut() = Some(bytes.to_vec());
        Ok(())
    }

    pub fn load_pending(&self) -> Result<Vec<u8>, AppError> {
        self.pending.borrow().clone().ok_or_else(|| "no pending operation stored".into())
    }

    pub fn clear_pending(&self) -> Result<(), AppError> {
        *self.pending.borrow_mut() = None;
        Ok(())
    }
}

/// A store for the driver's records, kept in memory and shared between its
/// clones, as two runs of an application share a database. A real
/// application uses its own database or the file store of the companion
/// crate, and encrypts what it stores.
#[derive(Clone, Default)]
pub struct MemoryStore {
    records: Rc<RefCell<HashMap<Vec<u8>, Record>>>,
}

impl kontofux_fints::blocking::Store for MemoryStore {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.records.borrow().get(&access.to_bytes()).cloned())
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), store::Error> {
        let mut records = self.records.borrow_mut();
        // Compare-and-swap: a writer with an outdated copy fails.
        if records.get(&access.to_bytes()).map(Record::generation) != expected {
            return Err(store::Error::new(store::Kind::Conflict));
        }
        records.insert(access.to_bytes(), record.clone());
        Ok(())
    }
}

/// The application's timer. The library never sleeps; the examples do not
/// either, the mock bank answers at once.
pub async fn sleep(duration: Duration) {
    println!("(would wait {duration:?})");
}

/// A minimal executor: polls one future on the current thread. The library
/// needs no runtime; a real application uses the one it already has.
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

/// Stand-in for the companion crate with the payload formats,
/// `kontofux-fints-formats`, which writes and reads the real documents.
pub mod formats {
    use kontofux_fints::payload::SepaDocument;
    use kontofux_fints::types::SepaDescriptor;

    use super::AppError;

    pub mod pain001 {
        use super::*;

        /// What the application wants to transfer.
        pub struct Transfer<'a> {
            pub creditor_name: &'a str,
            pub creditor_iban: &'a str,
            pub cents: u64,
            pub purpose: &'a str,
        }

        /// Writes a pain.001 document in a schema the bank accepts (here: a
        /// sketch of one, which the mock bank records without reading).
        pub fn credit_transfer(transfer: &Transfer<'_>, accepted: &[SepaDescriptor]) -> Result<SepaDocument, AppError> {
            let descriptor = accepted.iter().find(|descriptor| descriptor.as_str().contains("pain.001"));
            let descriptor = descriptor.ok_or("the bank accepts no pain.001 schema")?.clone();
            let xml = format!(
                "<Document xmlns=\"{}\"><CstmrCdtTrfInitn><CdtTrfTxInf><Amt><InstdAmt Ccy=\"EUR\">{}.{:02}</InstdAmt></Amt>\
                 <Cdtr><Nm>{}</Nm></Cdtr><CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct><RmtInf><Ustrd>{}</Ustrd></RmtInf>\
                 </CdtTrfTxInf></CstmrCdtTrfInitn></Document>",
                descriptor.as_str(),
                transfer.cents / 100,
                transfer.cents % 100,
                transfer.creditor_name,
                transfer.creditor_iban,
                transfer.purpose
            );
            Ok(SepaDocument::new(descriptor, xml.into_bytes()))
        }
    }

    pub mod camt052 {
        use super::*;

        /// One booked transaction, as far as this stand-in goes.
        #[derive(Debug)]
        pub struct Entry;

        /// The camt.052 versions this reader understands.
        pub fn schemas() -> Vec<SepaDescriptor> {
            ["urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"]
                .into_iter()
                .filter_map(|name| SepaDescriptor::new(name).ok())
                .collect()
        }

        /// Reads a camt.052 document (here: counts its entries).
        pub fn parse(document: &[u8]) -> Result<Vec<Entry>, AppError> {
            let text = std::str::from_utf8(document)?;
            Ok(text.matches("<Ntry>").map(|_| Entry).collect())
        }

        /// A camt.052 document with `entries` booked entries, as the mock
        /// bank of the examples sends it.
        pub fn sample(id: u32, entries: usize) -> Vec<u8> {
            let entry = "<Ntry><Amt Ccy=\"EUR\">12.50</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts></Ntry>";
            format!(
                "<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.052.001.08\"><BkToCstmrAcctRpt>\
                 <Rpt><Id>EXAMPLE-{id}</Id>{}</Rpt></BkToCstmrAcctRpt></Document>",
                entry.repeat(entries)
            )
            .into_bytes()
        }
    }
}
