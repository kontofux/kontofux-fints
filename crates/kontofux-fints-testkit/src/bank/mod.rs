//! An in-process bank that speaks FinTS 3.0 with PIN/TAN, built on the
//! library's own codecs (`../../kontofux-fints/docs/ARCHITECTURE.md` §17).
//!
//! The codecs are symmetric, so the bank reads what the library writes and
//! writes what the library reads, with the bank's segments instead of the
//! customer's. It runs whole dialogs: anonymous and authenticated
//! initialisation, synchronisation, the business transactions of
//! [`Transaction`], two-step TAN and decoupled approval, TAN media,
//! Verification of Payee, touchdown paging, dialog end and dialog timeout.
//! What it does is described by a [`Scenario`]; what it saw and did is kept
//! in a [`Ledger`].
//!
//! [`MockBank`] is a cloneable handle: the access under test owns one clone
//! as its transport, the test keeps another to look at the
//! [`ledger`](MockBank::ledger) and to act as the user's other device
//! ([`approve`](MockBank::approve)) or as time passing
//! ([`expire_dialogs`](MockBank::expire_dialogs)). A second access built on
//! a clone after a "restart" talks to the same bank.
//!
//! The bank is deterministic: ids are counters, and it has no clock. It
//! checks what a real bank would refuse (PIN, TAN, message numbers, dialog
//! ids, the TAN method of the dialog, permissions) and answers with the
//! return codes of the standard (Codes).
//!
//! The business transactions are handlers, one module each
//! (`handlers`); the bank's core (`server`: dialogs, security, strong
//! customer authentication, Verification of Payee, faults) is the same for
//! all of them.

mod account;
mod debit;
mod deviations;
mod exemption;
mod fault;
mod handlers;
mod instant;
mod internal;
mod ledger;
mod payee;
mod rah;
mod reshape;
mod returned;
mod scenario;
mod securities;
mod server;
mod services;
mod standing;
mod tan;
mod transaction;
mod trusted;

use std::fmt;

use kontofux_fints::setup::Setup;
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::{blocking, client};

pub use self::account::{MockAccount, MockBalance, MockPendingItems, MockStatement, StatementFormat};
pub use self::debit::{MockDebitBatch, MockDirectDebit};
pub use self::exemption::MockExemptionOrder;
pub use self::fault::{At, Fault};
pub use self::instant::InstantOutcome;
pub use self::internal::MockRecipientAccount;
pub use self::ledger::{ExecutedOrder, Ledger, ReceivedMessage};
pub use self::payee::PayeeOutcome;
pub use self::rah::{BANK_KEY_HOLDER, BankKeyPair, RahBank, RahLedger, Tamper};
pub use self::reshape::{Reshape, Target};
pub use self::returned::MockReturnableDebit;
pub use self::scenario::{Refusal, Scenario};
pub use self::securities::{MockDepot, MockImportantInformation, MockSecuritiesOrder};
pub use self::services::{MockElectronicStatement, ServicesLog};
pub use self::standing::{MockStandingOrder, MockSuspension};
pub use self::tan::{ChallengeContent, DecoupledPlan, MockTanMedium, MockTanMethod, TanFlow};
pub use self::transaction::{Sca, Transaction};
pub use self::trusted::MockTrustedPayee;

use self::debit::DebitBook;
use self::securities::book::SecuritiesBook;
use self::services::ServicesState;
use crate::error::Error;
use crate::fixtures;
use crate::shared::Shared;

/// The bank's side of the world: the scenario, what happened, and the
/// actions a test takes in place of the user or of time.
#[derive(Debug)]
pub(crate) struct Bank {
    pub(crate) scenario: Scenario,
    pub(crate) ledger: Ledger,
    /// The user approved pending decoupled orders on the other device,
    /// regardless of the number of polls.
    pub(crate) approved: bool,
    /// Dialogs, counters and the faults that happened.
    pub(crate) server: server::Server,
    /// The standing orders the bank holds now: the scenario's, as changed
    /// by the orders executed since.
    pub(crate) standing_orders: Vec<MockStandingOrder>,
    pub(crate) trusted: Vec<MockTrustedPayee>,
    pub(crate) exemptions: Vec<MockExemptionOrder>,
    /// The pending direct debits and batches the bank holds now: the
    /// scenario's, as changed by the orders executed since.
    pub(crate) debits: DebitBook,
    /// The securities orders the bank holds now: the scenario's, as
    /// changed by the orders executed since, and those held back.
    pub(crate) securities: SecuritiesBook,
    /// The account services now: PIN, statements, TAN media.
    pub(crate) services: ServicesState,
}

/// A handle to the mock bank. Clones share the bank.
#[derive(Clone)]
pub struct MockBank {
    bank: Shared<Bank>,
}

impl MockBank {
    /// A bank that behaves as `scenario` says.
    pub fn new(scenario: Scenario) -> Self {
        let standing_orders = scenario.standing_orders.clone();
        let trusted = scenario.trust.payees.clone();
        let exemptions = scenario.exemptions.clone();
        let debits = DebitBook::of(&scenario);
        let securities = SecuritiesBook::of(&scenario);
        let services = ServicesState::of(&scenario);
        let bank = Bank {
            scenario,
            ledger: Ledger::default(),
            approved: false,
            server: server::Server::default(),
            standing_orders,
            trusted,
            exemptions,
            debits,
            securities,
            services,
        };
        Self { bank: Shared::new(bank) }
    }

    /// The setup of an access of the scenario's user at this bank, with
    /// the test product of [`crate::fixtures`].
    pub fn setup(&self) -> Setup {
        let bank = self.bank.lock();
        fixtures::setup_for(bank.scenario.bank_code().clone(), bank.scenario.user_id().clone())
    }

    /// What the bank saw and did so far.
    pub fn ledger(&self) -> Ledger {
        self.bank.lock().ledger.clone()
    }

    /// The user approves every pending decoupled order on the other device
    /// now: the next status request finds it approved, whatever the
    /// scenario's number of polls.
    pub fn approve(&self) {
        self.bank.lock().approved = true;
    }

    /// The bank forgets every open dialog, as after its timeout: the next
    /// message in one of them is answered with return code 9800 (dialog
    /// aborted) [Formals B.7.6]. A decoupled order the user approved
    /// ([`Self::approve`]) is executed as its dialog goes, also while the
    /// client is still polling for it. A challenge of such a dialog can be answered
    /// in a new dialog only if the scenario allows it
    /// ([`Scenario::continue_across_dialogs`]).
    pub fn expire_dialogs(&self) {
        let mut bank = self.bank.lock();
        let across = bank.scenario.continue_across_dialogs;
        let dialogs = bank.server.dialogs.drain().map(|(_, dialog)| dialog).collect::<Vec<_>>();
        for dialog in dialogs {
            let pending = server::sca::dialog_gone(&mut bank, Some(dialog));
            // Orders keep waiting for their authorisation; a login cannot
            // be authorised in another dialog [PINTAN B.1].
            if let Some(order) = pending.filter(|pending| across && matches!(pending.work, server::Work::Order { .. }))
            {
                bank.server.detached.push(order);
            }
        }
    }

    /// Answers one message, as the transports do.
    ///
    /// # Errors
    ///
    /// A transport failure: the one a [`Fault::ConnectionLost`] asks for, or
    /// [`Kind::Other`] with [`Delivery::NotSent`] and the testkit's
    /// [`Error`] as source when the bank cannot answer at all.
    pub fn answer(&self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        let mut bank = self.bank.lock();
        bank.server.attempts += 1;
        let received = server::request::Received::read(request, bank.scenario.rah.as_ref());
        if let Some((dialog, number)) = received.as_ref().and_then(server::request::Received::undecryptable) {
            return rah::server::undecryptable(&mut bank, &dialog, number)
                .and_then(|mut response| {
                    rah::server::seal(&mut bank, None, &mut response.frame)?;
                    response.answer.finish(&response.frame)
                })
                .map_err(|error| transport::Error::new(Kind::Other, Delivery::Unknown).with_source(error));
        }
        let parsed = received.as_ref().and_then(server::request::Received::request);
        let fault = fault::take(&mut bank, parsed.as_ref());
        if let Some(
            Fault::ConnectionLost(Delivery::NotSent)
            | Fault::Crash(Delivery::NotSent)
            | Fault::Cancelled(Delivery::NotSent),
        ) = fault
        {
            drop(bank);
            return fault::before_delivery(fault);
        }
        let Some(parsed) = parsed else {
            return Err(transport::Error::new(Kind::Status(400), Delivery::Unknown)
                .with_source(Error::Malformed { what: "request" }));
        };
        bank.ledger.messages.push(ReceivedMessage {
            dialog: (!parsed.opens_dialog()).then(|| parsed.dialog.clone()),
            number: u32::from(parsed.number),
            segments: parsed.ids(),
            bytes: parsed.orders().map(|segment| segment.as_bytes().to_vec()).collect(),
        });
        let response = match fault {
            Some(Fault::Refused(code)) => {
                fault::refuse(&mut bank, &parsed, code).ok_or(EncodeError::Invalid { field: "dialog" })
            }
            _ => server::respond(&mut bank, &parsed),
        };
        if fault == Some(Fault::AbortedAfterProcessing) {
            fault::end_dialog(&mut bank, &parsed);
        }
        let response = response.and_then(|mut response| {
            if let Some(edits) = reshapes(&mut bank, &parsed) {
                reshape::apply(&mut response.answer, &parsed, &edits);
            }
            rah::server::seal(&mut bank, Some(&parsed), &mut response.frame)?;
            Ok(response)
        });
        drop(bank);
        let response =
            response.map_err(|error| transport::Error::new(Kind::Other, Delivery::Unknown).with_source(error))?;
        fault::after_delivery(fault, response)
    }
}

/// The edits of the scenario's reshapes that apply to `request`, each once
/// ([`Scenario::reshape`]).
fn reshapes(bank: &mut Bank, request: &server::request::Request<'_>) -> Option<Vec<Reshape>> {
    let attempt = bank.server.attempts;
    let mut edits = Vec::new();
    for (index, (at, reshape)) in bank.scenario.reshapes.iter().enumerate() {
        if !bank.server.reshaped.contains(&index) && at.fits(attempt, Some(request)) {
            bank.server.reshaped.push(index);
            edits.extend(reshape.iter().cloned());
        }
    }
    (!edits.is_empty()).then_some(edits)
}

/// The scenario names the user, and the ledger the user's activity: the
/// bank's size only.
impl fmt::Debug for MockBank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bank = self.bank.lock();
        f.debug_struct("MockBank").field("messages", &bank.ledger.messages().len()).finish_non_exhaustive()
    }
}

impl blocking::Transport for MockBank {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.answer(request)
    }
}

impl client::Transport for MockBank {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.answer(request)
    }
}
