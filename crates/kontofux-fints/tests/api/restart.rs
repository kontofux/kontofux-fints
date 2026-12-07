//! Continuations survive a restart: a challenge as bytes, or as the pending
//! challenge of a store, resumes in a new process exactly as in the first
//! (ARCHITECTURE §10.3, §11.1, §18.4, §18.5; GUIDE "After a restart").

use kontofux_fints::Error;
use kontofux_fints::op::{Balance, CreditTransfer, OperationKind};
use kontofux_fints::outcome::OrderStage;
use kontofux_fints::sca::{AnyChallenge, Challenge, PayeeStatus};
use kontofux_fints::state::{AccessState, StateError};
use kontofux_fints::store::Record;
use kontofux_fints::types::UserId;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, PayeeOutcome, Scenario};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, done, session, transfer};
use crate::support::{Driver, Flavour};

fn decoupled(polls: u32) -> Scenario {
    Scenario::new().tan_method(MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(polls))
}

/// The first process: suspends the test transfer and keeps what an
/// application without a store keeps, the state and the challenge as bytes.
fn suspended_transfer<F: Flavour>(scenario: Scenario) -> (MockBank, Vec<u8>, Vec<u8>) {
    let (bank, mut access) = session::<F>(scenario);
    let challenge = flow::challenge(access.execute(&fixtures::credentials(), transfer(1)));
    (bank, access.state().to_bytes(), challenge.to_bytes())
}

/// A new process of the same user, from the stored state.
fn new_process<F: Flavour>(bank: &MockBank, state: &[u8]) -> F::Access<kontofux_fints::store::MemoryStore> {
    F::build(bank.setup(), bank, AccessState::from_bytes(state).unwrap())
}

both_drivers!(
    a_decoupled_challenge_resumes_in_a_new_process_from_its_bytes,
    a_tan_prompt_is_shown_again_from_the_stored_bytes,
    a_stored_challenge_names_its_kind_and_reference_before_it_is_loaded,
    a_continuation_of_another_access_is_refused_before_sending,
    an_answer_for_another_access_is_refused_before_sending,
    a_continuation_the_bank_forgot_is_expired_and_safe_to_resubmit,
    a_continuation_crosses_dialogs_where_the_bank_allows_it,
    the_store_holds_the_challenge_before_it_is_handed_out,
    a_pending_approval_is_resumed_from_the_store_after_a_restart,
    a_still_pending_approval_is_stored_again,
    a_pending_challenge_can_be_discarded,
    a_damaged_pending_challenge_becomes_an_order_in_doubt,
    a_payee_decision_resumes_in_a_new_process_and_resubmits_the_order,
);

fn a_decoupled_challenge_resumes_in_a_new_process_from_its_bytes<F: Flavour>() {
    let (bank, state, pending) = suspended_transfer::<F>(decoupled(0));
    let mut access = new_process::<F>(&bank, &state);
    let credentials = fixtures::credentials();

    let Challenge::Decoupled(challenge) = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap() else {
        panic!("the stored challenge is decoupled");
    };
    done(access.resume(&credentials, challenge.poll()));
    access.end(&credentials).unwrap();
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_tan_prompt_is_shown_again_from_the_stored_bytes<F: Flavour>() {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "TAN").challenge_text("TAN für Überweisung an Max");
    let (bank, state, pending) = suspended_transfer::<F>(Scenario::new().tan_method(method));
    let mut access = new_process::<F>(&bank, &state);

    let Challenge::Tan(challenge) = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap() else {
        panic!("the stored challenge asks for a TAN");
    };
    assert_eq!(challenge.prompt().text(), "TAN für Überweisung an Max");
    done(access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())));
}

fn a_stored_challenge_names_its_kind_and_reference_before_it_is_loaded<F: Flavour>() {
    let (_bank, _state, pending) = suspended_transfer::<F>(Scenario::new());

    let any = AnyChallenge::from_bytes(&pending).unwrap();

    assert_eq!(any.kind(), OperationKind::CreditTransfer);
    assert_eq!(any.reference(), Some(fixtures::order_ref(1)));
    let any = any.downcast::<Balance>().expect_err("not a balance challenge");
    assert!(any.downcast::<CreditTransfer>().is_ok());
}

fn a_continuation_of_another_access_is_refused_before_sending<F: Flavour>() {
    let (bank, _state, pending) = suspended_transfer::<F>(Scenario::new());
    let other = fixtures::setup_for(fixtures::bank_code(), UserId::new("other-user").unwrap());
    let mut access = F::build(other, &bank, AccessState::new());
    let sent = flow::messages(&bank);

    let challenge = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap();
    let error = access.resume(&fixtures::credentials(), challenge.cancel()).unwrap_err();

    assert!(matches!(error, Error::WrongAccess), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
}

fn an_answer_for_another_access_is_refused_before_sending<F: Flavour>() {
    // A cancel sends nothing anyway; an answer would carry the TAN to the
    // dialog of another user (ARCHITECTURE §10.3).
    let (bank, _state, pending) = suspended_transfer::<F>(Scenario::new());
    let other = fixtures::setup_for(fixtures::bank_code(), UserId::new("other-user").unwrap());
    let mut access = F::build(other, &bank, AccessState::new());
    let sent = flow::messages(&bank);
    let Challenge::Tan(challenge) = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap() else {
        panic!("the stored challenge asks for a TAN");
    };

    let error = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::WrongAccess), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
    assert!(bank.ledger().executed().is_empty());
}

fn a_continuation_the_bank_forgot_is_expired_and_safe_to_resubmit<F: Flavour>() {
    let (bank, state, pending) = suspended_transfer::<F>(Scenario::new());
    bank.expire_dialogs();
    let mut access = new_process::<F>(&bank, &state);

    let Challenge::Tan(challenge) = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap() else {
        panic!("the stored challenge asks for a TAN");
    };
    let error = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::DialogGone(_)), "the order was never authorised: {error:?}");
    assert!(bank.ledger().executed().is_empty());
}

fn a_continuation_crosses_dialogs_where_the_bank_allows_it<F: Flavour>() {
    let (bank, state, pending) = suspended_transfer::<F>(Scenario::new().continue_across_dialogs(true));
    bank.expire_dialogs();
    let mut access = new_process::<F>(&bank, &state);

    let Challenge::Tan(challenge) = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap() else {
        panic!("the stored challenge asks for a TAN");
    };
    done(access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())));
    assert_eq!(bank.ledger().executed().len(), 1);
}

/// A first process with a store that suspends the test transfer and ends
/// without answering (a crash, or the application was closed).
fn suspended_with_store<F: Flavour>(scenario: Scenario) -> (MockBank, MemoryStore) {
    let bank = MockBank::new(scenario);
    let store = MemoryStore::new();
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    let challenge = flow::challenge(access.execute(&fixtures::credentials(), transfer(1)));
    drop(challenge);
    (bank, store)
}

fn the_store_holds_the_challenge_before_it_is_handed_out<F: Flavour>() {
    let (bank, store) = suspended_with_store::<F>(Scenario::new());

    let restarted = F::load(bank.setup(), &bank, store).unwrap();

    let pending = restarted.pending_challenge().expect("the pending challenge");
    assert_eq!(pending.kind(), OperationKind::CreditTransfer);
    assert_eq!(pending.reference(), Some(fixtures::order_ref(1)));
    assert!(restarted.orders_in_doubt().is_empty());
}

fn a_pending_approval_is_resumed_from_the_store_after_a_restart<F: Flavour>() {
    let (bank, store) = suspended_with_store::<F>(decoupled(0));
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    let credentials = fixtures::credentials();

    let Ok(Challenge::Decoupled(challenge)) = access.pending_challenge().unwrap().downcast::<CreditTransfer>() else {
        panic!("a decoupled transfer challenge");
    };
    done(access.resume(&credentials, challenge.poll()));
    access.end(&credentials).unwrap();
    assert!(access.pending_challenge().is_none(), "answered: it cannot be answered twice");
    let restarted = F::load(bank.setup(), &bank, store).unwrap();
    assert!(restarted.pending_challenge().is_none());
    assert_eq!(restarted.accepted_orders().len(), 1);
}

fn a_still_pending_approval_is_stored_again<F: Flavour>() {
    let (bank, store) = suspended_with_store::<F>(decoupled(1));
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();

    let Ok(Challenge::Decoupled(challenge)) = access.pending_challenge().unwrap().downcast::<CreditTransfer>() else {
        panic!("a decoupled transfer challenge");
    };
    let next = flow::challenge(access.resume(&fixtures::credentials(), challenge.poll()));

    assert!(next.not_sent().is_none(), "the poll was sent: still waiting for the user");
    let restarted = F::load(bank.setup(), &bank, store).unwrap();
    assert!(restarted.pending_challenge().is_some(), "the new challenge is already in the store");
    assert!(restarted.orders_in_doubt().is_empty());
}

fn a_pending_challenge_can_be_discarded<F: Flavour>() {
    let (bank, store) = suspended_with_store::<F>(Scenario::new());
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    let sent = flow::messages(&bank);

    assert!(access.discard_challenge().unwrap());
    assert!(!access.discard_challenge().unwrap());
    assert!(F::load(bank.setup(), &bank, store).unwrap().pending_challenge().is_none());
    assert_eq!(flow::messages(&bank), sent);
    assert!(bank.ledger().executed().is_empty(), "a discarded challenge's order is never authorised");
}

/// Damages the stored challenge's own bytes: the record still names kind
/// and dialog of the challenge, the challenge's first section (its kind,
/// one byte after the 11-byte envelope head and the 6-byte section head)
/// holds a code no kind has. Its other sections stay readable: both
/// envelopes get their checksum again, as a release that wrote another
/// kind code would have written them.
fn damage_pending_challenge<F: Flavour>(bank: &MockBank, store: &MemoryStore) {
    let access = bank.setup().access().clone();
    let pending = F::load(bank.setup(), bank, store.clone()).unwrap().pending_challenge().expect("a challenge");
    let record = store.record(&access).expect("the record");
    let mut bytes = record.bytes().to_vec();
    let len = pending.as_bytes().len();
    let at = bytes.windows(len).position(|window| window == pending.as_bytes()).unwrap();
    bytes[at + 17] = 0xff;
    reseal(&mut bytes[at..at + len]);
    reseal(&mut bytes);
    store.put(&access, Record::new(record.generation(), bytes));
}

/// Writes the CRC-32 of an envelope's bytes into its last four bytes.
fn reseal(envelope: &mut [u8]) {
    let (covered, trailer) = envelope.split_at_mut(envelope.len() - 4);
    let mut crc = u32::MAX;
    for byte in covered.iter() {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    trailer.copy_from_slice(&(!crc).to_be_bytes());
}

fn a_damaged_pending_challenge_becomes_an_order_in_doubt<F: Flavour>() {
    // A decoupled approval: the user may have approved it on the other
    // device already, so the order must not silently vanish (§11.1).
    let (bank, store) = suspended_with_store::<F>(decoupled(1));
    damage_pending_challenge::<F>(&bank, &store);

    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();

    assert!(access.pending_challenge().is_none(), "it cannot be answered");
    let [intent] = access.orders_in_doubt() else { panic!("one order in doubt") };
    assert_eq!(intent.order().kind(), OperationKind::CreditTransfer);
    assert_eq!(intent.order().stage(), OrderStage::Authorisation);
    assert_eq!(intent.reference(), Some(&fixtures::order_ref(1)));
    let damage = access.damaged_challenge().expect("the damage is reported");
    assert_eq!(damage.kind(), OperationKind::CreditTransfer);
    // The error names the damaged section.
    assert_eq!(damage.error(), &StateError::CorruptSection { section: "operation" });
    assert_eq!(damage.intent(), Some(intent.id()));

    // The repair is written: the order stays in doubt, the report was once.
    access.save().unwrap();
    let restarted = F::load(bank.setup(), &bank, store).unwrap();
    assert_eq!(restarted.orders_in_doubt().len(), 1);
    assert!(restarted.pending_challenge().is_none() && restarted.damaged_challenge().is_none());
}

/// The stored bytes are untrusted input: refused, not trusted.
#[test]
fn damaged_challenge_bytes_are_refused() {
    assert!(Challenge::<CreditTransfer>::from_bytes(b"HBCI garbage").is_err());
    assert!(AnyChallenge::from_bytes(&[]).is_err());
}

fn a_payee_decision_resumes_in_a_new_process_and_resubmits_the_order<F: Flavour>() {
    // The persisted payee challenge holds the result, the notice and the
    // order, which the confirmation sends again unchanged [VOP C.10.7.1.2].
    let notice = "Bei Freigabe trotz Abweichung haftet die Bank nicht.";
    let scenario = Scenario::new().payee_check(PayeeOutcome::NoMatch).payee_notice(notice);
    let (bank, state, pending) = suspended_transfer::<F>(scenario);
    let mut access = new_process::<F>(&bank, &state);

    let challenge = Challenge::<CreditTransfer>::from_bytes(&pending).unwrap();
    let Challenge::Payee(payee) = &challenge else { panic!("the stored challenge is a payee decision") };
    assert_eq!((payee.check().status(), payee.check().notice()), (&PayeeStatus::NoMatch, Some(notice)));
    let receipt = flow::finish(&mut access, challenge).unwrap();

    assert_eq!(receipt.value().payee().map(|check| check.status()), Some(&PayeeStatus::NoMatch));
    let ledger = bank.ledger();
    assert_eq!((ledger.executed().len(), ledger.payee_confirmations()), (1, 1));
    assert!(ledger.executed()[0].payee_confirmed());
}
