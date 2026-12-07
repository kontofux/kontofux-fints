//! What becomes of an order at each point where it can fail, beyond the
//! failure matrix of `doubt.rs`: a pending approval that is given up on any
//! path, a refusal that must not be answered in a new dialog, a call that is
//! interrupted, and a payee check that is still pending (API.md
//! §4.1, §7).

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::client;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::CreditTransfer;
use kontofux_fints::outcome::{DoubtReason, OrderFate};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, PayeeStatus};
use kontofux_fints::setup::AccessId;
use kontofux_fints::store::{self, Durability, Generation, Record};
use kontofux_fints::transport;
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockTanMethod, PayeeOutcome, Reshape, Sca, Scenario, Target};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::executor::block_on;
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, decoupled, payee, session, tan, transfer};
use crate::support::{Driver, Flavour};

both_drivers!(
    an_approval_replaced_by_the_next_challenge_becomes_an_order_in_doubt,
    a_tan_answer_refused_without_evidence_of_a_lost_dialog_is_not_repeated,
    a_status_indifferent_answer_to_a_tan_is_never_repeated,
    a_login_challenge_in_the_way_of_a_repeat_is_given_up,
    a_pending_payee_check_survives_a_restart_and_authorised_nothing,
    a_used_tan_in_the_repeat_of_a_tan_answer_leaves_the_order_in_doubt,
    a_used_tan_in_the_repeat_of_a_reads_tan_answer_is_no_order_in_doubt,
);

fn waiting_approval() -> Scenario {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(100).max_polls(None);
    Scenario::new().tan_method(method)
}

fn an_approval_replaced_by_the_next_challenge_becomes_an_order_in_doubt<F: Flavour>() {
    // API.md §4.1: the user may have approved transfer 1 on the other
    // device; whether the bank executes it without a status request is not
    // known (PINTAN B.4.2.2). Dropping its challenge and going on must not
    // make it vanish (path "replaced").
    let (bank, mut access) = session::<F>(waiting_approval());
    let credentials = fixtures::credentials();
    let first = decoupled(access.execute(&credentials, transfer(1)));
    drop(first);
    flow::login(&mut access);

    let second = flow::challenge(access.execute(&credentials, transfer(2)));

    let [intent] = access.orders_in_doubt() else { panic!("transfer 1 is in doubt") };
    assert_eq!(intent.reference(), Some(&fixtures::order_ref(1)));
    assert_eq!(intent.doubt(), Some(DoubtReason::ChallengeDropped));
    assert_eq!(second.dialog(), access.pending_challenge().unwrap().downcast::<CreditTransfer>().unwrap().dialog());
    assert!(bank.ledger().executed().is_empty());
}

fn a_tan_answer_refused_without_evidence_of_a_lost_dialog_is_not_repeated<F: Flavour>() {
    // 9110 for the message proves the TAN authorised nothing
    // [Formals B.7.5.2], but not that the bank forgot the dialog: the
    // answer is not given again in a new dialog by the library.
    let code = ReturnCode::new(9110).unwrap();
    let scenario = Scenario::new().continue_across_dialogs(true).fault(At::Authorisation, Fault::Refused(code));
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    let opened = bank.ledger().dialogs_opened();

    let error = access.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    let Error::DialogGone(gone) = &error else { panic!("expected the refused answer, got {error:?}") };
    assert!(!gone.dialog_unknown());
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert_eq!(bank.ledger().dialogs_opened(), opened, "no second dialog");
    assert!(access.orders_in_doubt().is_empty());
}

fn a_status_indifferent_answer_to_a_tan_is_never_repeated<F: Flavour>() {
    // [Formals B.7.5.2] 9000: "Das Kundenprodukt darf den Auftrag
    // anschließend nicht erneut einreichen": the order stays
    // in doubt, and no repeat can clear that.
    let code = ReturnCode::STATUS_INDETERMINATE;
    let scenario = Scenario::new().continue_across_dialogs(true).fault(At::Authorisation, Fault::Refused(code));
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    let (opened, sent) = (bank.ledger().dialogs_opened(), flow::messages(&bank));

    let error = access.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::AnswerOpen);
    assert_eq!(bank.ledger().dialogs_opened(), opened, "no second dialog");
    assert!(flow::messages(&bank) <= sent + 2, "the answer and at most the end of its dialog");
    let [intent] = access.orders_in_doubt() else { panic!("one order in doubt") };
    assert_eq!(doubt.intent(), Some(intent.id()));
}

fn a_login_challenge_in_the_way_of_a_repeat_is_given_up<F: Flavour>() {
    // The new dialog for the repeat needs a TAN for its own login.
    // That challenge is never shown: it is given up, its dialog ended, and
    // the record does not keep it; the first attempt's result stands.
    let scenario = Scenario::new().continue_across_dialogs(true).login_sca(Sca::Required);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    bank.expire_dialogs();
    let opened = bank.ledger().dialogs_opened();

    let error = access.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(&error, Error::DialogGone(gone) if gone.dialog_unknown()), "{error:?}");
    assert_eq!(bank.ledger().dialogs_opened(), opened + 1, "one attempt at a new dialog");
    assert!(access.pending_challenge().is_none(), "the login challenge is not kept");
    assert_eq!(access.dialog_state(), DialogState::Closed);
    assert!(bank.ledger().executed().is_empty());
}

fn a_pending_payee_check_survives_a_restart_and_authorised_nothing<F: Flavour>() {
    // A payee check still being computed [VOP C.10.7.1.1]: the process ends.
    // The next one finds the challenge; nothing was authorised, so
    // discarding it leaves no order in doubt.
    let bank = MockBank::new(Scenario::new().payee_check(PayeeOutcome::pending(3, PayeeOutcome::NoMatch)));
    let store = MemoryStore::new();
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    let pending = payee(access.execute(&fixtures::credentials(), transfer(1)));
    assert!(matches!(pending.check().status(), PayeeStatus::Pending { .. }));
    drop((pending, access));

    let mut restarted = F::load(bank.setup(), &bank, store).unwrap();

    let stored = restarted.pending_challenge().expect("the pending payee check");
    assert!(matches!(stored.downcast::<CreditTransfer>(), Ok(Challenge::Payee(_))));
    assert!(restarted.discard_challenge().unwrap());
    assert!(restarted.orders_in_doubt().is_empty());
    assert!(bank.ledger().executed().is_empty());
}

/// A transport that passes requests to the mock bank and never answers the
/// one with an order: the future of the call is dropped while it waits, as
/// an application with a timeout around the call does.
struct Stalling {
    bank: MockBank,
}

impl client::Transport for Stalling {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        if request.windows(5).any(|window| window == b"HKCCS") {
            std::future::pending::<()>().await;
        }
        client::Transport::round_trip(&mut self.bank, request).await
    }
}

/// A store whose record is shared with the test.
#[derive(Clone, Default)]
struct Shared(std::sync::Arc<std::sync::Mutex<kontofux_fints::store::MemoryStore>>);

impl client::Store for Shared {
    async fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(self.0.lock().unwrap().get(access))
    }

    async fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), store::Error> {
        self.0.lock().unwrap().put(access, expected, record)
    }
}

/// Polls `future` once and drops it: a cancelled call.
fn poll_once_and_drop<F: std::future::Future>(future: F) {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_pending(), "the call waits for the bank");
}

#[test]
fn an_async_call_dropped_while_its_order_is_in_flight_leaves_the_order_in_doubt() {
    // API.md §7, cancellation: the write-ahead intent stays as
    // "interrupted", in memory and in the store; the dialog is gone.
    let bank =
        MockBank::new(Scenario::new().sca(kontofux_fints_testkit::bank::Transaction::CreditTransfer, Sca::Exempt));
    let store = Shared::default();
    let load = |store: &Shared| {
        let builder = client::Access::builder(bank.setup(), Stalling { bank: bank.clone() });
        block_on(
            builder
                .clock(FixedClock::default())
                .entropy(InsecureCountingEntropy::default())
                .store(store.clone())
                .load(),
        )
        .unwrap()
    };
    let mut access = load(&store);
    flow::set_up(&mut access);
    flow::login(&mut access);
    let credentials: Credentials = fixtures::credentials();

    poll_once_and_drop(access.execute(&credentials, transfer(1)));

    let [intent] = access.orders_in_doubt() else { panic!("the order is in doubt") };
    assert_eq!(intent.doubt(), Some(DoubtReason::Interrupted));
    assert_eq!(access.dialog_state(), DialogState::Closed);
    let restarted = load(&store);
    assert_eq!(restarted.orders_in_doubt().first().and_then(|intent| intent.doubt()), Some(DoubtReason::Interrupted));
    flow::login(&mut access);
}

fn a_used_tan_in_the_repeat_of_a_tan_answer_leaves_the_order_in_doubt<F: Flavour>() {
    // The bank executed the order on the TAN, then answered
    // with 9800 alone, so the answer is given again in a new dialog
    // [PINTAN B.1]. 9943 "TAN bereits verbraucht" there [Codes B.4] says the
    // first attempt used the TAN: the premise of the repeat was wrong.
    let segment = |id| Target::Segment(SegmentId::from_static(id));
    let gone = [
        Reshape::Clear(segment("HKTAN")),
        Reshape::Clear(segment("HKCCS")),
        Reshape::MessageCode(ReturnCode::DIALOG_ABORTED),
    ];
    let scenario = || Scenario::new().continue_across_dialogs(true).reshape(At::Authorisation, gone.clone());
    // The repeat is the third message after the challenge (TAN, new login,
    // repeat): counted on a twin of the session, which is deterministic.
    let (twin, mut twin_access) = session::<F>(scenario());
    drop(tan(twin_access.execute(&fixtures::credentials(), transfer(1))));
    let repeat = u32::try_from(flow::messages(&twin) + 3).unwrap();
    let used = [
        Reshape::Clear(segment("HKTAN")),
        Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
        Reshape::add(segment("HKTAN"), ReturnCode::TAN_USED),
    ];
    let (bank, mut access) = session::<F>(scenario().reshape(At::Message(repeat), used));
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));

    let error = access.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    assert_eq!(error.order_fate(), OrderFate::InDoubt, "{error:?}");
    assert_eq!(access.orders_in_doubt().len(), 1);
    assert_eq!(bank.ledger().executed().len(), 1, "it was in fact executed");
}

fn a_used_tan_in_the_repeat_of_a_reads_tan_answer_is_no_order_in_doubt<F: Flavour>() {
    // 9943 in the repeat of a TAN answer [Codes B.4] puts an
    // order in doubt; a read has no order to settle, so it stays
    // a used TAN, never "in doubt" with the remedy `Settle`.
    use kontofux_fints::error::{Remedy, TanProblem};
    use kontofux_fints::op::Balance;
    use kontofux_fints_testkit::bank::Transaction;
    let segment = |id| Target::Segment(SegmentId::from_static(id));
    let gone = [
        Reshape::Clear(segment("HKTAN")),
        Reshape::Clear(segment("HKSAL")),
        Reshape::MessageCode(ReturnCode::DIALOG_ABORTED),
    ];
    let scenario = || {
        Scenario::new()
            .sca(Transaction::Balance, Sca::Required)
            .continue_across_dialogs(true)
            .reshape(At::Authorisation, gone.clone())
    };
    // The repeat is the third message after the challenge (TAN, new login,
    // repeat): counted on a twin of the session, which is deterministic.
    let (twin, mut twin_access) = session::<F>(scenario());
    drop(tan(twin_access.execute(&fixtures::credentials(), Balance::of(fixtures::account()))));
    let repeat = u32::try_from(flow::messages(&twin) + 3).unwrap();
    let used = [
        Reshape::Clear(segment("HKTAN")),
        Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
        Reshape::add(segment("HKTAN"), ReturnCode::TAN_USED),
    ];
    let (_bank, mut access) = session::<F>(scenario().reshape(At::Message(repeat), used));
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, Balance::of(fixtures::account())));

    let error = access.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    let Error::WrongTan(refusal) = &error else { panic!("expected a used TAN, got {error:?}") };
    assert_eq!(refusal.problem(), TanProblem::AlreadyUsed);
    assert_eq!(error.remedy(), Remedy::AskForTan);
    assert!(access.orders_in_doubt().is_empty());
}
