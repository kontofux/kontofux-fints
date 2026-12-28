//! The engine's `Transmit::receive` with arbitrary bank bytes, in each
//! state the golden exchanges reach: every [`Stage`] replays the exchanges
//! before it with the vectors' answers and then feeds the fuzz bytes as the
//! answer to its own request.
//!
//! The states before a stage that need no open dialog are computed once
//! ([`OnceLock`]); a dialog cannot be cached (it is deliberately not
//! `Clone`), so the exchange that opens it is replayed per run.

use std::sync::OnceLock;

use kontofux_fints::dialog::{Anonymous, Authenticated, Dialog, End, Exec, Flow, Open, Operation, Progress, Transmit};
use kontofux_fints::op::{
    Accounts, Balance, BatchTransfer, CreateStandingOrder, CreditTransfer, ScheduledTransfer, StandingOrders,
    StatementFormat,
};
use kontofux_fints::sca::Challenge;
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::TanMethodId;

mod business;

use self::business::{
    batch_total, business, business_login, exemption_list, monthly, november, payee_check, pending_list,
    recipient_list, returnable_list, statement_next_page, transfer_tan, trusted_list,
};
pub(crate) use self::business::{business_state, login_challenge, transfer_challenge};
use crate::world::{SequenceEntropy, account, credentials, document, env, setup, tan};

/// The requests whose answers are fuzzed, in the order of the golden
/// exchanges. The selector of the fuzz input picks one (modulo the count).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Anonymous initialisation [Formals C.5].
    AnonymousInit,
    /// End of the anonymous dialog.
    AnonymousEnd,
    /// Synchronisation [Formals C.8].
    Sync,
    /// End of the synchronisation dialog.
    SyncEnd,
    /// Login asking for a TAN [PINTAN B.4.3.3].
    LoginTan,
    /// The TAN of the login.
    LoginTanAnswer,
    /// Login with a decoupled method [PINTAN B.4.3.4].
    LoginDecoupled,
    /// A status request of the decoupled login.
    DecoupledPoll,
    /// The TAN media dialog [PINTAN C.3.1].
    TanMedia,
    /// Login with an SCA exemption at the bank of the business exchanges.
    BusinessLogin,
    /// HKSPA.
    Accounts,
    /// HKSAL.
    Balance,
    /// HKKAZ, first page.
    StatementMt940,
    /// HKCAZ, first page.
    StatementCamt,
    /// HKCCS with HKTAN process 4.
    Transfer,
    /// The TAN of the transfer.
    TransferTan,
    /// HKCCS with HKVPP at the bank with Verification of Payee [VOP C.10.7].
    PayeeCheck,
    /// HKIPZ with HKTAN process 4 [Messages C.10.2.9.1].
    Instant,
    /// HKCSE with HKTAN process 4 [Messages C.10.2.2.1].
    Scheduled,
    /// HKCCM with HKTAN process 4 [Messages C.10.3.1.1].
    Batch,
    /// HKCDE with HKTAN process 4 [Messages C.10.2.3.1].
    StandingCreate,
    /// HKCDB: the list of standing orders [Messages C.10.2.3.4].
    StandingList,
    /// HKKAZ with the touchdown point of the first page [Formals B.6.3].
    StatementNextPage,
    /// HKVMK without HKTAN at the bank that lists pending transactions
    /// [Messages C.2.1.1.5].
    PendingList,
    /// HKCUB at the bank that keeps recipient accounts [Messages
    /// C.10.2.8.2.1].
    RecipientList,
    /// HKDSB at the bank that takes back direct debits [Messages
    /// C.10.2.5.3].
    ReturnableList,
    /// HKPWB at the bank that keeps trusted payees [Messages C.11.4.3].
    TrustedList,
    /// HKFRD at the bank that keeps exemption orders [Messages C.9.1.1].
    ExemptionList,
}

impl Stage {
    /// Every stage.
    pub const ALL: [Self; 28] = [
        Self::AnonymousInit,
        Self::AnonymousEnd,
        Self::Sync,
        Self::SyncEnd,
        Self::LoginTan,
        Self::LoginTanAnswer,
        Self::LoginDecoupled,
        Self::DecoupledPoll,
        Self::TanMedia,
        Self::BusinessLogin,
        Self::Accounts,
        Self::Balance,
        Self::StatementMt940,
        Self::StatementCamt,
        Self::Transfer,
        Self::TransferTan,
        Self::PayeeCheck,
        Self::Instant,
        Self::Scheduled,
        Self::Batch,
        Self::StandingCreate,
        Self::StandingList,
        Self::StatementNextPage,
        Self::PendingList,
        Self::RecipientList,
        Self::ReturnableList,
        Self::TrustedList,
        Self::ExemptionList,
    ];

    /// The stage of a selector.
    pub fn of(selector: u8) -> Self {
        Self::ALL[usize::from(selector) % Self::ALL.len()]
    }

    /// The vectors' answer to the request of this stage: the base of a
    /// patch and the seed of the corpus.
    pub fn golden_answer(self) -> &'static [u8] {
        match self {
            Self::AnonymousInit => vector!("dialogs/anonymous/01-init.response.fints"),
            Self::AnonymousEnd => vector!("dialogs/anonymous/02-end.response.fints"),
            Self::Sync => vector!("dialogs/sync/01-sync.response.fints"),
            Self::SyncEnd => vector!("dialogs/sync/02-end.response.fints"),
            Self::LoginTan => vector!("dialogs/login_tan/01-init.response.fints"),
            Self::LoginTanAnswer => vector!("dialogs/login_tan/02-tan.response.fints"),
            Self::LoginDecoupled => vector!("dialogs/decoupled/01-init.response.fints"),
            Self::DecoupledPoll => vector!("dialogs/decoupled/02-poll.response.fints"),
            Self::TanMedia => vector!("business/tan-media/01-init.response.fints"),
            Self::BusinessLogin => vector!("business/bank/03-login.response.fints"),
            Self::Accounts => vector!("business/accounts/02-spa.response.fints"),
            Self::Balance => vector!("business/balance/02-sal.response.fints"),
            Self::StatementMt940 => vector!("business/statement-mt940/02-page.response.fints"),
            Self::StatementCamt => vector!("business/statement-camt/02-page.response.fints"),
            Self::Transfer => vector!("business/transfer/02-order.response.fints"),
            Self::TransferTan => vector!("business/transfer/03-tan.response.fints"),
            Self::PayeeCheck => vector!("business/vop-close-match/02-order.response.fints"),
            Self::Instant => vector!("business/instant/02-order.response.fints"),
            Self::Scheduled => vector!("business/scheduled/02-order.response.fints"),
            Self::Batch => vector!("business/batch/02-order.response.fints"),
            Self::StandingCreate => vector!("business/standing-create/02-order.response.fints"),
            Self::StandingList => vector!("business/standing-delete/02-list.response.fints"),
            Self::StatementNextPage => vector!("business/statement-mt940/03-page.response.fints"),
            Self::PendingList => vector!("business/pending/02-page.response.fints"),
            Self::RecipientList => vector!("business/internal-list/02-page.response.fints"),
            Self::ReturnableList => vector!("business/return-list/02-list.response.fints"),
            Self::TrustedList => vector!("business/trust-list/02-list.response.fints"),
            Self::ExemptionList => vector!("business/exempt-list/02-list.response.fints"),
        }
    }

    /// Replays the exchanges before this stage, builds its request and
    /// feeds `answer` to it. Whatever the engine makes of the answer is
    /// fine; it must not panic. Returns whether `receive` accepted it.
    pub fn run(self, answer: &[u8]) -> bool {
        match self {
            Self::AnonymousInit => anonymous_init(answer),
            Self::AnonymousEnd => anonymous_end(answer),
            Self::Sync => sync(answer),
            Self::SyncEnd => sync_end(answer),
            Self::LoginTan => login_tan(answer),
            Self::LoginTanAnswer => login_tan_answer(answer),
            Self::LoginDecoupled => login_decoupled(answer),
            Self::DecoupledPoll => decoupled_poll(answer),
            Self::TanMedia => tan_media(answer),
            Self::BusinessLogin => business_login(answer),
            Self::Accounts => business(Accounts::all(), answer),
            Self::Balance => business(Balance::of(account()), answer),
            Self::StatementMt940 => business(november(StatementFormat::Mt940), answer),
            Self::StatementCamt => business(november(StatementFormat::Camt), answer),
            Self::Transfer => business(CreditTransfer::new(account(), document()), answer),
            Self::TransferTan => transfer_tan(answer),
            Self::PayeeCheck => payee_check(answer),
            Self::Instant => business(CreditTransfer::new(account(), document()).instant(), answer),
            Self::Scheduled => business(ScheduledTransfer::new(account(), document()), answer),
            Self::Batch => business(BatchTransfer::new(account(), document()).total(batch_total()), answer),
            Self::StandingCreate => business(CreateStandingOrder::new(account(), document(), monthly()), answer),
            Self::StandingList => business(StandingOrders::of(account()), answer),
            Self::StatementNextPage => statement_next_page(answer),
            Self::PendingList => pending_list(answer),
            Self::RecipientList => recipient_list(answer),
            Self::ReturnableList => returnable_list(answer),
            Self::TrustedList => trusted_list(answer),
            Self::ExemptionList => exemption_list(answer),
        }
    }
}

/// The keys every flow of the golden exchanges reads its answer with: the
/// world's credentials in an authenticated dialog, nothing in an anonymous
/// one ([`Flow::Keys`]).
trait Keyed: Flow {
    fn keys(credentials: &Credentials) -> Self::Keys<'_>;
}

impl Keyed for Open<Anonymous> {
    fn keys(_: &Credentials) {}
}

impl Keyed for End<Anonymous> {
    fn keys(_: &Credentials) {}
}

impl Keyed for Open<Authenticated> {
    fn keys(credentials: &Credentials) -> &Credentials {
        credentials
    }
}

impl<O: Operation> Keyed for Exec<O> {
    fn keys(credentials: &Credentials) -> &Credentials {
        credentials
    }
}

impl Keyed for End<Authenticated> {
    fn keys(credentials: &Credentials) -> &Credentials {
        credentials
    }
}

/// Feeds a vector's answer: a step of a golden prefix, which must succeed.
fn golden<F: Keyed>(
    transmit: Transmit<F>,
    answer: &[u8],
    state: &mut AccessState,
    entropy: &mut SequenceEntropy,
) -> Progress<F> {
    let credentials = credentials();
    transmit.receive(answer, F::keys(&credentials), state, &mut env(entropy)).expect("a golden answer is accepted")
}

/// Feeds the fuzz bytes. On success, the state the engine left behind must
/// still be one it can persist and load again.
fn fuzzed<F: Keyed>(
    transmit: Transmit<F>,
    answer: &[u8],
    state: &mut AccessState,
    entropy: &mut SequenceEntropy,
) -> bool {
    let credentials = credentials();
    let accepted = transmit.receive(answer, F::keys(&credentials), state, &mut env(entropy)).is_ok();
    if accepted {
        crate::persisted::assert_state_round_trip(&state.to_bytes());
    }
    accepted
}

fn done<F: Flow>(progress: Progress<F>) -> F::Done {
    match progress {
        Progress::Done(done) => done,
        _ => panic!("a golden exchange is done"),
    }
}

fn challenge<F: Flow>(progress: Progress<F>) -> F::Challenge {
    match progress {
        Progress::Challenge(challenge) => challenge,
        _ => panic!("a golden exchange asks for SCA"),
    }
}

fn anonymous_init(answer: &[u8]) -> bool {
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::<Anonymous>::open(&setup(), &state, &mut env(&mut entropy)).expect("open");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn anonymous_end(answer: &[u8]) -> bool {
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::<Anonymous>::open(&setup(), &state, &mut env(&mut entropy)).expect("open");
    let opened = done(golden(transmit, Stage::AnonymousInit.golden_answer(), &mut state, &mut entropy));
    let transmit = opened.dialog.end(&mut env(&mut entropy)).expect("end");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

/// After the anonymous dialog: BPD 12.
fn with_bpd() -> AccessState {
    static STATE: OnceLock<AccessState> = OnceLock::new();
    STATE.get_or_init(|| fetch_bpd(Stage::AnonymousInit.golden_answer())).clone()
}

fn fetch_bpd(bpd: &[u8]) -> AccessState {
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::<Anonymous>::open(&setup(), &state, &mut env(&mut entropy)).expect("open");
    let opened = done(golden(transmit, bpd, &mut state, &mut entropy));
    let transmit = opened.dialog.end(&mut env(&mut entropy)).expect("end");
    done(golden(transmit, Stage::AnonymousEnd.golden_answer(), &mut state, &mut entropy));
    state
}

fn sync(answer: &[u8]) -> bool {
    let mut state = with_bpd();
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::synchronize(&setup(), &state, &credentials(), &mut env(&mut entropy)).expect("sync");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn sync_end(answer: &[u8]) -> bool {
    let mut state = with_bpd();
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::synchronize(&setup(), &state, &credentials(), &mut env(&mut entropy)).expect("sync");
    let executed = done(golden(transmit, Stage::Sync.golden_answer(), &mut state, &mut entropy));
    let transmit = executed.dialog.end(&credentials(), &mut env(&mut entropy)).expect("end");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn synchronize(mut state: AccessState) -> AccessState {
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::synchronize(&setup(), &state, &credentials(), &mut env(&mut entropy)).expect("sync");
    let executed = done(golden(transmit, Stage::Sync.golden_answer(), &mut state, &mut entropy));
    let transmit = executed.dialog.end(&credentials(), &mut env(&mut entropy)).expect("end");
    done(golden(transmit, Stage::SyncEnd.golden_answer(), &mut state, &mut entropy));
    state
}

/// After the anonymous dialog and the synchronisation, with TAN method
/// `method` (912: two-step TAN, 913: decoupled).
pub(crate) fn synchronised(method: u16) -> AccessState {
    static STATES: OnceLock<AccessState> = OnceLock::new();
    let mut state = STATES.get_or_init(|| synchronize(with_bpd())).clone();
    state.select_tan_method(TanMethodId::new(method).expect("method")).expect("select");
    state
}

fn open_login(state: &AccessState, entropy: &mut SequenceEntropy) -> Transmit<Open<Authenticated>> {
    Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(entropy)).expect("login")
}

fn login_tan(answer: &[u8]) -> bool {
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn login_tan_answer(answer: &[u8]) -> bool {
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    let Challenge::Tan(pending) =
        challenge(golden(transmit, Stage::LoginTan.golden_answer(), &mut state, &mut entropy))
    else {
        panic!("the golden login asks for a TAN");
    };
    let transmit =
        Dialog::resume(pending.answer(tan()), &setup(), &credentials(), &mut env(&mut entropy)).expect("resume");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn login_decoupled(answer: &[u8]) -> bool {
    let mut state = synchronised(913);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn decoupled_poll(answer: &[u8]) -> bool {
    let mut state = synchronised(913);
    let mut entropy = SequenceEntropy::default();
    let transmit = open_login(&state, &mut entropy);
    let progress = golden(transmit, Stage::LoginDecoupled.golden_answer(), &mut state, &mut entropy);
    let Challenge::Decoupled(pending) = challenge(progress) else {
        panic!("the golden login asks for a decoupled approval");
    };
    let transmit = Dialog::resume(pending.poll(), &setup(), &credentials(), &mut env(&mut entropy)).expect("resume");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

fn tan_media(answer: &[u8]) -> bool {
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::default();
    let transmit = Dialog::list_tan_media(&setup(), &state, &credentials(), &mut env(&mut entropy)).expect("media");
    fuzzed(transmit, answer, &mut state, &mut entropy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Input;

    /// What the fuzz target does with its input; whether the answer was
    /// accepted.
    fn engine_receive(data: &[u8]) -> bool {
        let input = Input::split(data).expect("a selector");
        let stage = Stage::of(input.selector);
        stage.run(&input.bytes(stage.golden_answer()))
    }

    #[test]
    fn a_state_with_a_system_id_outside_its_format_loads_again() {
        // Found by the fuzzer: a patch of the synchronisation's answer that
        // leaves a NUL byte at the end of the system id in HISYN. The
        // engine keeps the id as the bank sent it; the state must still
        // load after it was saved.
        // (The selector: a patch, bit 7, of the stage `Sync`.)
        let found = [130, 0, 195, 0, 9, 93, 0, 0, 0, 0, 0, 0, 0, 0, 134, 0, 0, 134, 0, 0, 0, 1, 255, 195, 0];
        assert!(engine_receive(&found), "the answer is accepted");
    }
}
