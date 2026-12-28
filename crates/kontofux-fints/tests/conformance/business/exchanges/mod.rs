//! Golden exchanges of whole business transactions through the sans-IO
//! engine, byte for byte against the vectors under `tests/vectors/business/`
//! (described in `tests/vectors/business/README.md`).
//!
//! The world is the one of [`crate::dialogs`] (bank `280:12345678`, user
//! `testuser`, 4 December 2026 12:00:00, a fresh `SequenceEntropy` per
//! dialog), with a bank that offers the business transactions: BPD version
//! 20 ([`plain_bank`]) or, with Verification of Payee, version 21
//! ([`vop_bank`]). Each scenario starts from a dialog opened with an SCA
//! exemption (3076, [PINTAN B.4.3.3 (A)]) that carries the UPD; the dialog
//! end is the one of [`crate::dialogs`] and is not repeated here.
//!
//! None of the vectors is an example of the specification: the business
//! chapters show no complete messages. They are built strictly from the
//! segment tables, with the canonical segment examples of the sibling
//! modules of [`super`], and each scenario names the passages it follows.
//!
//! | Module | Scenarios |
//! |---|---|
//! | [`read`] | accounts after login (UPD + HKSPA), balance, statement MT940 and camt with two touchdown pages |
//! | [`pending`] | the bank's own list of transactions not booked yet, in two pages (bank of BPD 22) |
//! | [`internal`] | the recipient accounts in two pages, a transfer to one of them without a TAN (bank of BPD 22) |
//! | [`payments`] | single transfer with two-step TAN, instant, scheduled and batch transfer |
//! | [`debit`] | SEPA direct debits: CORE debit, B2B debit and batch with TAN, list of the pending debits, cancellation (bank of BPD 22) |
//! | [`returned`] | the debits the payer can return, for a period, and the return of one with a TAN (bank of BPD 22) |
//! | [`exemption`] | the user's exemption orders: the list with a certificate, and an order submitted, one changed and one deleted, each with a TAN (bank of BPD 22) |
//! | [`trusted`] | the user's trusted payees: the list, and an entry added, one changed and one removed, each with a TAN (bank of BPD 22) |
//! | [`standing`] | standing order create, list and delete |
//! | [`vop`] | Verification of Payee: match, close match, no match, not applicable, batch with pain.002 |
//! | [`securities`] | the securities bank: depot statement in two pages, turnovers, order with TAN, order status, cancellation |
//! | [`tan_media`] | the dialog that lists the TAN media (`list_tan_media`) |
//! | [`services`] | electronic statement (PDF) and its acknowledgement, statement overview, PIN change, mobile phone, TAN generator synchronisation in a dialog of its own (BPD 22) |

mod debit;
mod exemption;
mod internal;
mod payments;
mod pending;
mod read;
mod returned;
mod securities;
mod services;
mod standing;
mod tan_media;
mod trusted;
mod vop;

use kontofux_fints::dialog::{Anonymous, Authenticated, Dialog, Exec, Executed, Operation, Progress};
use kontofux_fints::feedback::Reply;
use kontofux_fints::payload::SepaDocument;
use kontofux_fints::sca::{Challenge, TanChallenge};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{AccountRef, TanMethodId};

use super::values::{BIC, IBAN, PAIN_001, bic, descriptor, iban};
use crate::dialogs::{built, challenge, done, exchange};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup, tan};

/// The pain.001 document of every payment of the exchanges (95 bytes,
/// synthetic): its content is transparent to FinTS [Messages C.10.2.1].
pub const DOCUMENT: &[u8] =
    b"<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09\"><CstmrCdtTrfInitn/></Document>";

/// An open dialog with the access it belongs to and the entropy of the
/// dialog.
pub struct Session {
    pub state: AccessState,
    pub dialog: Option<Dialog<Authenticated>>,
    entropy: SequenceEntropy,
}

/// The user's account as the application keeps it: IBAN and BIC.
pub fn account() -> AccountRef {
    AccountRef::sepa(iban(IBAN), Some(bic(BIC)))
}

/// The payment document, under the schema the bank lists in HISPAS.
pub fn document() -> SepaDocument {
    SepaDocument::new(descriptor(PAIN_001), DOCUMENT.to_vec())
}

/// Logged in at the bank without Verification of Payee (BPD 20).
pub fn plain_bank() -> Session {
    login(
        vector!("business/bank/01-bpd.response.fints"),
        vector!("business/bank/02-sync.request.fints"),
        vector!("business/bank/03-login.request.fints"),
    )
}

/// Logged in at the bank that requires Verification of Payee (BPD 21 with
/// HIVPPS and HIVPAS [VOP C.10.7.1]).
pub fn vop_bank() -> Session {
    login(
        vector!("business/vop-bank/01-bpd.response.fints"),
        vector!("business/vop-bank/02-sync.request.fints"),
        vector!("business/vop-bank/03-login.request.fints"),
    )
}

/// The anonymous dialog with the bank's BPD [Formals C.5], the
/// synchronisation [Formals C.8] and the login of [PINTAN B.4.3.3],
/// answered with 3076 and the UPD [Formals C.3.2.3].
fn login(bpd: &[u8], sync: &[u8], login: &[u8]) -> Session {
    bank(bpd, sync, login, vector!("business/bank/03-login.response.fints"))
}

/// As [`login`], at a bank whose login answer has user parameter data of its
/// own: for the transactions the bank of BPD 20 does not offer.
pub fn bank(bpd: &[u8], sync: &[u8], login: &[u8], response: &[u8]) -> Session {
    let mut state = AccessState::new();
    fetch_bpd(&mut state, bpd);
    synchronize(&mut state, sync);
    state.select_tan_method(TanMethodId::new(912).unwrap()).unwrap();
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), &state, &credentials(), &mut env(&mut entropy)));
    let opened = done(exchange(transmit, login, response, &mut state, &mut entropy));
    Session { state, dialog: Some(opened.dialog), entropy }
}

/// The anonymous dialog of [`crate::dialogs`], answered with `bpd`.
fn fetch_bpd(state: &mut AccessState, bpd: &[u8]) {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Anonymous>::open(&setup(), state, &mut env(&mut entropy)));
    let request = vector!("dialogs/anonymous/01-init.request.fints");
    let opened = done(exchange(transmit, request, bpd, state, &mut entropy));
    let transmit = built(opened.dialog.end(&mut env(&mut entropy)));
    let request = vector!("dialogs/anonymous/02-end.request.fints");
    done(exchange(transmit, request, vector!("dialogs/anonymous/02-end.response.fints"), state, &mut entropy));
}

/// The synchronisation of [`crate::dialogs`]; only its first request differs
/// (the BPD version in HKVVB).
fn synchronize(state: &mut AccessState, request: &[u8]) {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::synchronize(&setup(), state, &credentials(), &mut env(&mut entropy)));
    let response = vector!("dialogs/sync/01-sync.response.fints");
    let executed = done(exchange(transmit, request, response, state, &mut entropy));
    let transmit = built(executed.dialog.end(&credentials(), &mut env(&mut entropy)));
    let request = vector!("dialogs/sync/02-end.request.fints");
    done(exchange(transmit, request, vector!("dialogs/sync/02-end.response.fints"), state, &mut entropy));
}

impl Session {
    /// Sends `op` in the open dialog: `request` must be exactly what the
    /// engine builds, `response` is fed to it.
    pub fn execute<O: Operation>(&mut self, op: O, request: &[u8], response: &[u8]) -> Progress<Exec<O>> {
        let dialog = self.dialog.take().expect("the dialog is in a challenge");
        let transmit = dialog
            .execute(op, &self.state, &credentials(), &mut env(&mut self.entropy))
            .unwrap_or_else(|refused| panic!("the request was refused: {:?}", refused.error()));
        exchange(transmit, request, response, &mut self.state, &mut self.entropy)
    }

    /// Answers a TAN challenge with the TAN of the fixture
    /// [PINTAN B.4.2.1.1 Schritt 2a].
    pub fn answer<O: Operation>(
        &mut self,
        challenge: TanChallenge<O>,
        request: &[u8],
        response: &[u8],
    ) -> Progress<Exec<O>> {
        let resume = challenge.answer(tan());
        let transmit = built(Dialog::resume(resume, &setup(), &credentials(), &mut env(&mut self.entropy)));
        exchange(transmit, request, response, &mut self.state, &mut self.entropy)
    }

    /// Sends the continuation `resume` of a challenge.
    pub fn resume<O: Operation>(
        &mut self,
        resume: kontofux_fints::sca::Resume<O>,
        request: &[u8],
        response: &[u8],
    ) -> Progress<Exec<O>> {
        let transmit = built(Dialog::resume(resume, &setup(), &credentials(), &mut env(&mut self.entropy)));
        exchange(transmit, request, response, &mut self.state, &mut self.entropy)
    }

    /// The flow is done and the bank accepted the order: keeps the dialog
    /// for the next request and returns the reply.
    pub fn accepted<O: Operation>(&mut self, progress: Progress<Exec<O>>) -> Reply<O::Output> {
        let Executed { dialog, outcome, .. } = done(progress);
        self.dialog = Some(dialog);
        outcome.unwrap_or_else(|rejection| panic!("rejected: {rejection:?}"))
    }
}

/// The challenge of a progress, which must ask for a TAN.
pub fn tan_challenge<O: Operation>(progress: Progress<Exec<O>>) -> TanChallenge<O> {
    match challenge(progress) {
        Challenge::Tan(tan) => tan,
        other => panic!("expected a TAN challenge, got {other:?}"),
    }
}
