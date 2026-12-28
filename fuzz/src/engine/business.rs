//! The stages at the bank of the business exchanges (`vectors/business`):
//! after its login, one business transaction each.

use std::sync::OnceLock;

use kontofux_fints::dialog::{Authenticated, Dialog, Exec, Login, Operation, Paged, Transmit};
use kontofux_fints::op::{
    CreditTransfer, ExemptionOrders, PendingTransactions, RecipientAccounts, ReturnableDebits, StandingOrderSchedule,
    Statement, StatementFormat, TrustedPayees,
};
use kontofux_fints::sca::Challenge;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{Amount, Currency, Decimal, TanMethodId};

use super::{Stage, challenge, done, fetch_bpd, fuzzed, golden, open_login, synchronised, synchronize};
use crate::world::{SequenceEntropy, account, credentials, date, descriptor, document, env, setup, tan};

/// The bank of the business exchanges before the login: BPD 20 (or 21 with
/// Verification of Payee), synchronised, method 912.
pub(super) fn business_bank(payee_check: bool) -> AccessState {
    static PLAIN: OnceLock<AccessState> = OnceLock::new();
    static VOP: OnceLock<AccessState> = OnceLock::new();
    let (cell, bpd) = if payee_check {
        (&VOP, vector!("business/vop-bank/01-bpd.response.fints"))
    } else {
        (&PLAIN, vector!("business/bank/01-bpd.response.fints"))
    };
    let mut state = cell.get_or_init(|| synchronize(fetch_bpd(bpd))).clone();
    state.select_tan_method(TanMethodId::new(912).expect("method")).expect("select");
    state
}

pub(super) fn business_login(answer: &[u8]) -> bool {
    let mut state = business_bank(false);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

/// A logged-in dialog at the business bank, its state and entropy.
pub(super) fn logged_in(payee_check: bool) -> (Dialog<Authenticated>, AccessState, SequenceEntropy) {
    let mut state = business_bank(payee_check);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    let opened = done(golden(transmit, Stage::BusinessLogin.golden_answer(), &mut state, &mut entropy));
    (opened.dialog, state, entropy)
}

pub(super) fn execute<O: Operation>(op: O, payee_check: bool) -> (Transmit<Exec<O>>, AccessState, SequenceEntropy) {
    let (dialog, state, mut entropy) = logged_in(payee_check);
    let Ok(transmit) = dialog.execute(op, &state, &credentials(), &mut env(&mut entropy)) else {
        panic!("the golden operation is sent");
    };
    (transmit, state, entropy)
}

pub(super) fn business<O: Operation>(op: O, answer: &[u8]) -> bool {
    let (transmit, mut state, mut entropy) = execute(op, false);
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

pub(super) fn november(format: StatementFormat) -> Statement {
    let statement = Statement::of(account()).since(date(2026, 11, 1)).until(date(2026, 11, 30)).prefer(format);
    match format {
        StatementFormat::Camt => statement.camt_schemas([descriptor("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08")]),
        _ => statement,
    }
}

/// The control sum of the golden batch: the test document's 15 EUR.
pub(super) fn batch_total() -> Amount {
    Amount { value: Decimal::new(1500, 2).expect("amount"), currency: Currency::new("EUR").expect("currency") }
}

/// The schedule of the golden standing order: monthly on the first from
/// 1 January 2027.
pub(super) fn monthly() -> StandingOrderSchedule {
    StandingOrderSchedule::monthly(date(2027, 1, 1), 1, 1).expect("schedule")
}

/// The second page of the golden MT940 statement: the first page is
/// answered with the vector, then its touchdown point is sent.
pub(super) fn statement_next_page(answer: &[u8]) -> bool {
    let (transmit, mut state, mut entropy) = execute(november(StatementFormat::Mt940), false);
    let progress = golden(transmit, Stage::StatementMt940.golden_answer(), &mut state, &mut entropy);
    let executed = done(progress);
    let Ok(reply) = executed.outcome else { panic!("the golden first page is read") };
    let touchdown = reply.touchdown().cloned().expect("the golden first page is cut");
    let next = november(StatementFormat::Mt940).continue_from(touchdown);
    let Ok(transmit) = executed.dialog.execute(next, &state, &credentials(), &mut env(&mut entropy)) else {
        panic!("the golden next page is sent");
    };
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

/// The list of pending transactions at the bank whose BPD offer it and
/// whose UPD permit it (`vectors/business/pending-bank`).
pub(super) fn pending_list(answer: &[u8]) -> bool {
    static BANK: OnceLock<AccessState> = OnceLock::new();
    let bpd = vector!("business/pending-bank/01-bpd.response.fints");
    let login = vector!("business/pending-bank/03-login.response.fints");
    listing(&BANK, bpd, login, PendingTransactions::of(account()).without_tan(), answer)
}

/// The recipient accounts of internal transfers, likewise
/// (`vectors/business/internal-bank`).
pub(super) fn recipient_list(answer: &[u8]) -> bool {
    static BANK: OnceLock<AccessState> = OnceLock::new();
    let bpd = vector!("business/internal-bank/01-bpd.response.fints");
    let login = vector!("business/internal-bank/03-login.response.fints");
    listing(&BANK, bpd, login, RecipientAccounts::of(account()), answer)
}

/// The direct debits that can be returned, likewise
/// (`vectors/business/return-bank`).
pub(super) fn returnable_list(answer: &[u8]) -> bool {
    static BANK: OnceLock<AccessState> = OnceLock::new();
    let bpd = vector!("business/return-bank/01-bpd.response.fints");
    let login = vector!("business/return-bank/03-login.response.fints");
    listing(&BANK, bpd, login, ReturnableDebits::of(account()), answer)
}

/// The user's trusted payees, likewise (`vectors/business/trust-bank`).
pub(super) fn trusted_list(answer: &[u8]) -> bool {
    static BANK: OnceLock<AccessState> = OnceLock::new();
    let bpd = vector!("business/trust-bank/01-bpd.response.fints");
    let login = vector!("business/trust-bank/03-login.response.fints");
    listing(&BANK, bpd, login, TrustedPayees::of(account()), answer)
}

/// The user's exemption orders, likewise (`vectors/business/exempt-bank`).
pub(super) fn exemption_list(answer: &[u8]) -> bool {
    static BANK: OnceLock<AccessState> = OnceLock::new();
    let bpd = vector!("business/exempt-bank/01-bpd.response.fints");
    let login = vector!("business/exempt-bank/03-login.response.fints");
    listing(&BANK, bpd, login, ExemptionOrders::all(), answer)
}

/// The answer to `request` at a bank with parameter data of its own,
/// synchronised once in `bank`.
fn listing<O: Operation>(
    bank: &OnceLock<AccessState>,
    bpd: &'static [u8],
    login: &[u8],
    request: O,
    answer: &[u8],
) -> bool {
    let mut state = bank.get_or_init(|| synchronize(fetch_bpd(bpd))).clone();
    state.select_tan_method(TanMethodId::new(912).expect("method")).expect("select");
    let mut entropy = SequenceEntropy::default();
    let opened = done(golden(open_login(&state, &mut entropy), login, &mut state, &mut entropy));
    let Ok(transmit) = opened.dialog.execute(request, &state, &credentials(), &mut env(&mut entropy)) else {
        panic!("the golden request is sent");
    };
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

pub(super) fn transfer_tan(answer: &[u8]) -> bool {
    let (transmit, mut state, mut entropy) = execute(CreditTransfer::new(account(), document()), false);
    let progress = golden(transmit, Stage::Transfer.golden_answer(), &mut state, &mut entropy);
    let Challenge::Tan(pending) = challenge(progress) else {
        panic!("the golden transfer asks for a TAN");
    };
    let transmit =
        Dialog::resume(pending.answer(tan()), &setup(), &credentials(), &mut env(&mut entropy)).expect("resume");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

pub(super) fn payee_check(answer: &[u8]) -> bool {
    let (transmit, mut state, mut entropy) = execute(CreditTransfer::new(account(), document()), true);
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

/// The login challenge of the golden exchange: a TAN (912) or a decoupled
/// approval (913).
pub(crate) fn login_challenge(method: u16) -> Challenge<Login> {
    let mut state = synchronised(method);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    let answer = if method == 913 { Stage::LoginDecoupled } else { Stage::LoginTan }.golden_answer();
    challenge(golden(transmit, answer, &mut state, &mut entropy))
}

/// The challenge of the golden transfer: a TAN, or the confirmation of a
/// close match at the bank with Verification of Payee.
pub(crate) fn transfer_challenge(payee_check: bool) -> Challenge<CreditTransfer> {
    let (transmit, mut state, mut entropy) = execute(CreditTransfer::new(account(), document()), payee_check);
    let answer = if payee_check { Stage::PayeeCheck } else { Stage::Transfer }.golden_answer();
    challenge(golden(transmit, answer, &mut state, &mut entropy))
}

/// The state after the login at the bank of the business exchanges: BPD,
/// UPD, system id and TAN method.
pub(crate) fn business_state() -> AccessState {
    logged_in(true).1
}
