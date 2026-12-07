//! The record's bookkeeping and encoding.

use super::*;
use crate::dialog::Dialog;
use crate::dialog::OrderStage;
use crate::limits::Limits;
use crate::op::CreditTransfer;
use crate::outcome::DoubtReason;
use crate::sca::Challenge;
use crate::setup::{Product, Setup};
use crate::types::{BankCode, Date, OrderRef, ProductId, Time, UserId};

fn access(user: &str) -> AccessId {
    AccessId::new(BankCode::germany("10010010").unwrap(), UserId::new(user).unwrap(), None)
}

fn order(dialog: &str, stage: OrderStage) -> OrderIntent {
    OrderIntent::new(OperationKind::CreditTransfer, stage, DialogId::new(dialog).unwrap(), 3)
}

fn noon() -> Timestamp {
    Timestamp::new(Date::new(2026, 11, 18).unwrap(), Time::new(12, 0, 5).unwrap())
}

/// A pending transfer challenge as the record keeps it: its bytes are a
/// real persisted challenge, which loading reads completely.
fn challenge(dialog: &str) -> StoredChallenge {
    let id = DialogId::new(dialog).unwrap();
    let suspended = Challenge::<CreditTransfer>::tan_for_test(Dialog::for_test(&setup(), id.clone()))
        .referring_for_test("DE89-order");
    StoredChallenge { kind: OperationKind::CreditTransfer, dialog: id, bytes: suspended.to_bytes() }
}

/// A pending decoupled approval of a transfer.
fn approval(dialog: &str) -> StoredChallenge {
    let id = DialogId::new(dialog).unwrap();
    let suspended = Challenge::<CreditTransfer>::decoupled_for_test(Dialog::for_test(&setup(), id.clone()))
        .referring_for_test("DE89-order");
    StoredChallenge { kind: OperationKind::CreditTransfer, dialog: id, bytes: suspended.to_bytes() }
}

fn setup() -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

/// The record of `journal` with a pending challenge of `kind` whose bytes
/// are `bytes`.
fn record_with_challenge(kind: OperationKind, bytes: Vec<u8>) -> Record {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    journal.remember(StoredChallenge { kind, dialog: DialogId::new("D7").unwrap(), bytes }, noon());
    commit(&mut journal, &state)
}

#[test]
fn a_damaged_challenge_of_an_order_becomes_an_order_in_doubt() {
    let mut bytes = challenge("D7").bytes;
    bytes.truncate(bytes.len() - 1);
    let record = record_with_challenge(OperationKind::CreditTransfer, bytes);

    let (loaded, state) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();

    assert!(loaded.challenge().is_none());
    let [intent] = loaded.intents() else { panic!("one order in doubt") };
    let expected =
        OrderIntent::new(OperationKind::CreditTransfer, OrderStage::Authorisation, DialogId::new("D7").unwrap(), 0);
    assert_eq!(intent.order().kind(), expected.kind());
    assert_eq!((intent.order().stage(), intent.order().dialog()), (expected.stage(), expected.dialog()));
    assert_eq!(intent.recorded_at(), noon());
    let damage = loaded.damaged().expect("reported");
    assert_eq!((damage.kind(), damage.intent()), (OperationKind::CreditTransfer, Some(intent.id())));
    assert!(loaded.pending(&state.unwrap()).is_some(), "the repair is written at the next persistence point");
}

/// A TAN-media transaction is an order like a transfer: its
/// damaged challenge is not simply gone.
#[test]
fn a_damaged_challenge_of_a_tan_media_order_becomes_an_order_in_doubt() {
    let record = record_with_challenge(OperationKind::RegisterMobile, b"damaged".to_vec());

    let (loaded, _) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();

    let [intent] = loaded.intents() else { panic!("one order in doubt") };
    assert_eq!(intent.order().kind(), OperationKind::RegisterMobile);
    assert_eq!(loaded.damaged().and_then(DamagedChallenge::intent), Some(intent.id()));
}

#[test]
fn a_challenge_of_another_kind_than_the_record_names_is_damaged() {
    let record = record_with_challenge(OperationKind::Balance, challenge("D7").bytes);

    let (loaded, _) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();

    let damage = loaded.damaged().expect("reported");
    assert_eq!(damage.error(), &StateError::WrongKind);
    assert!(damage.intent().is_none() && loaded.intents().is_empty(), "a balance request is no order");
    assert!(loaded.challenge().is_none());
}

#[test]
fn an_intact_challenge_is_not_reported() {
    let record = record_with_challenge(OperationKind::CreditTransfer, challenge("D7").bytes);

    let (loaded, _) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();

    assert!(loaded.damaged().is_none() && loaded.intents().is_empty());
    assert_eq!(loaded.challenge(), Some(&challenge("D7")));
}

fn bound_state(user: &str) -> AccessState {
    let mut state = AccessState::new();
    assert!(state.bind(&access(user)));
    state
}

/// Writes the pending replacement as a store would accept it.
fn commit(journal: &mut Journal, state: &AccessState) -> Record {
    let write = journal.pending(state).expect("something to write");
    journal.written(&write);
    write.record().clone()
}

#[test]
fn a_new_access_is_written_once_and_then_only_when_something_changed() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    let write = journal.pending(&state).unwrap();
    assert_eq!((write.expected(), write.record().generation()), (None, Generation::FIRST));
    journal.written(&write);
    assert!(journal.pending(&state).is_none());

    journal.begin(&order("D1", OrderStage::Submission), noon());
    let write = journal.pending(&state).unwrap();
    assert_eq!((write.expected(), write.record().generation()), (Some(Generation::FIRST), Generation::new(2)));
}

#[test]
fn state_challenge_and_intents_round_trip_as_one_record() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    let id = journal.begin(&order("D1", OrderStage::Authorisation), noon());
    journal.remember(challenge("D1"), noon());
    let record = commit(&mut journal, &state);
    assert!(record.bytes().starts_with(b"HBCIR"));

    let (loaded, loaded_state) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();
    assert_eq!(loaded_state, Some(state.clone()));
    assert_eq!(loaded.challenge(), Some(&challenge("D1")));
    let [intent] = loaded.intents() else { panic!("one intent") };
    assert_eq!((intent.id(), intent.recorded_at()), (id, noon()));
    assert_eq!(intent.order(), &order("D1", OrderStage::Authorisation));
    // What was loaded is what the store has: nothing to write.
    assert!(loaded.pending(&loaded_state.unwrap()).is_none());
    assert!(!format!("{loaded:?}").contains("DE89"));
}

#[test]
fn a_record_of_another_access_is_refused() {
    let mut journal = Journal::new(access("user"));
    let record = commit(&mut journal, &bound_state("user"));
    let error = Journal::decode(&access("somebody else"), &record, noon(), &Limits::default()).unwrap_err();
    assert!(matches!(error, Error::WrongAccess), "{error}");

    // Also when only the state inside names another access.
    let mut journal = Journal::new(access("user"));
    let record = commit(&mut journal, &bound_state("somebody else"));
    assert!(matches!(
        Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap_err(),
        Error::WrongAccess
    ));
}

#[test]
fn damaged_records_are_refused_whole() {
    let corrupt = |sections: &[Section]| {
        let record = Record::new(Generation::FIRST, persist::encode(persist::Kind::Record, sections));
        let error = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap_err();
        assert!(
            matches!(
                error,
                Error::State(StateError::Corrupt | StateError::CorruptSection { .. } | StateError::Truncated)
            ),
            "{error}"
        );
    };
    let owner = Section { tag: SECTION_ACCESS, bytes: access("user").to_bytes() };
    // No owner, two owners, an unknown kind of operation, a cut intent, an impossible date.
    corrupt(&[]);
    corrupt(&[owner.clone(), owner.clone()]);
    corrupt(&[owner.clone(), Section { tag: SECTION_CHALLENGE, bytes: vec![99, 0] }]);
    corrupt(&[owner.clone(), Section { tag: SECTION_INTENT, bytes: vec![0; 5] }]);
    let mut journal = Journal::new(access("user"));
    journal.begin(&order("D1", OrderStage::Submission), noon());
    let mut intent = encode_intent(&journal.intents()[0]);
    intent[14] = 13; // month
    corrupt(&[owner, Section { tag: SECTION_INTENT, bytes: intent }]);

    let state_bytes = Record::new(Generation::FIRST, AccessState::new().to_bytes());
    let error = Journal::decode(&access("user"), &state_bytes, noon(), &Limits::default()).unwrap_err();
    assert!(matches!(error, Error::State(StateError::WrongKind)), "{error}");
}

#[test]
fn sections_of_a_newer_release_survive() {
    let sections = [
        Section { tag: SECTION_ACCESS, bytes: access("user").to_bytes() },
        Section { tag: 0x7001, bytes: b"future".to_vec() },
    ];
    let record = Record::new(Generation::new(4), persist::encode(persist::Kind::Record, &sections));
    let (mut journal, state) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();
    assert!(state.is_none());
    let written = commit(&mut journal, &bound_state("user"));
    assert_eq!(written.generation(), Generation::new(5));
    let sections = persist::decode(persist::Kind::Record, written.bytes()).unwrap();
    assert!(sections.contains(&Section { tag: 0x7001, bytes: b"future".to_vec() }));
}

#[test]
fn intents_get_ids_that_are_not_reused() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    let first = journal.begin(&order("D1", OrderStage::Submission), noon());
    commit(&mut journal, &state);
    assert_eq!(journal.settle(first).unwrap().id(), first);
    assert!(journal.settle(first).is_none());
    commit(&mut journal, &state);
    let second = journal.begin(&order("D1", OrderStage::Submission), noon());
    assert!(second > first);
}

/// Why an order is in doubt survives a restart: before its answer the
/// record says "interrupted" (a crash, a dropped future), afterwards what
/// the answer said.
#[test]
fn the_reason_of_a_doubt_is_recorded_and_survives_a_restart() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    let interrupted = journal.begin(&order("D1", OrderStage::Submission), noon());
    let lost = journal.begin(&order("D1", OrderStage::Submission), noon());
    journal.set_reason(lost, DoubtReason::NoAnswer);
    let record = commit(&mut journal, &state);

    let (loaded, _) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();

    assert_eq!(loaded.reason(interrupted), Some(DoubtReason::Interrupted));
    assert_eq!(loaded.intents()[1].doubt(), Some(DoubtReason::NoAnswer));
}

/// The record never drops an order: how many it admits is the
/// driver's decision, made before an order is sent.
#[test]
fn orders_are_never_dropped() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    for _ in 0..100 {
        let id = journal.begin(&order("D1", OrderStage::Submission), noon());
        journal.accept(id);
        journal.begin(&order("D1", OrderStage::Submission), noon());
    }
    let record = commit(&mut journal, &state);
    let (loaded, _) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();
    assert_eq!((loaded.accepted().len(), loaded.intents().len()), (100, 100));
    assert!(loaded.accepted().iter().all(|accepted| accepted.doubt().is_none()));
}

#[test]
fn an_accepted_order_is_kept_with_its_reference_until_it_is_acknowledged() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    let reference = OrderRef::new("payment-42").unwrap();
    let referred = order("D1", OrderStage::Authorisation).with_reference(Some(reference.clone()));
    let id = journal.begin(&referred, noon());
    let in_doubt = commit(&mut journal, &state);
    let (loaded, _) = Journal::decode(&access("user"), &in_doubt, noon(), &Limits::default()).unwrap();
    assert_eq!(loaded.intents()[0].reference(), Some(&reference));
    assert!(loaded.accepted().is_empty());

    // One write moves the order from "in doubt" to "accepted".
    journal.accept(id);
    let record = commit(&mut journal, &state);
    let (mut loaded, loaded_state) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();
    assert!(loaded.intents().is_empty());
    let [accepted] = loaded.accepted() else { panic!("one accepted order") };
    assert_eq!((accepted.id(), accepted.reference(), accepted.recorded_at()), (id, Some(&reference), noon()));
    assert!(loaded.pending(&loaded_state.unwrap()).is_none());

    // Its id is not given to the next order while it is listed.
    assert!(loaded.begin(&order("D1", OrderStage::Submission), noon()) > id);
    let taken = loaded.acknowledge(id).unwrap();
    assert!(loaded.accepted().is_empty() && loaded.acknowledge(id).is_none());
    loaded.reinstate_accepted(taken);
    assert_eq!(loaded.accepted()[0].id(), id);
}

#[test]
fn a_damaged_reference_or_reason_is_refused() {
    let mut journal = Journal::new(access("user"));
    let referred = order("D1", OrderStage::Submission).with_reference(OrderRef::new("ref").ok());
    journal.begin(&referred, noon());
    let good = encode_intent(&journal.intents()[0]);
    assert_eq!(decode_intent(&good, true).unwrap(), journal.intents()[0]);
    let mut blank = good.clone();
    blank[good.len() - 2] = b' ';
    assert!(matches!(decode_intent(&blank, true), Err(StateError::Corrupt)));
    let mut unknown = good.clone();
    *unknown.last_mut().unwrap() = 99;
    assert!(matches!(decode_intent(&unknown, true), Err(StateError::Corrupt)));
    assert!(matches!(decode_intent(&good, false), Err(StateError::Corrupt)), "an accepted order is in no doubt");
    assert!(matches!(decode_intent(&good[..good.len() - 1], true), Err(StateError::Truncated)));
}

#[test]
fn a_challenge_leaves_only_with_its_own_dialog() {
    let mut journal = Journal::new(access("user"));
    journal.remember(challenge("D1"), noon());
    assert!(journal.release(&DialogId::new("D2").unwrap(), Release::Answered, noon()).is_none());
    assert!(journal.release(&DialogId::new("D1").unwrap(), Release::Answered, noon()).is_some());
    assert!(journal.challenge().is_none());
    journal.remember(challenge("D1"), noon());
    assert!(journal.release_any(Release::Discarded, noon()).is_some());
    assert!(journal.release_any(Release::Discarded, noon()).is_none());
    assert!(journal.intents().is_empty(), "an unanswered TAN challenge authorised nothing");
}

/// Every way a pending decoupled approval of an order leaves the record
/// unanswered makes the order an order in doubt (docs/API.md §4.1):
/// replaced by the next challenge, discarded, given up by its dialog going
/// on. Taking it back restores the record.
#[test]
fn a_given_up_approval_of_an_order_becomes_an_order_in_doubt() {
    for reason in [Release::Replaced, Release::Discarded, Release::DialogContinued] {
        let mut journal = Journal::new(access("user"));
        journal.remember(approval("D1"), noon());

        let released = match reason {
            Release::Replaced => {
                journal.remember(challenge("D2"), noon());
                None
            }
            _ => journal.release(&DialogId::new("D1").unwrap(), reason, noon()),
        };

        let [intent] = journal.intents() else { panic!("{reason:?}: one order in doubt") };
        assert_eq!(intent.doubt(), Some(DoubtReason::ChallengeDropped), "{reason:?}");
        assert_eq!(intent.order().stage(), OrderStage::Authorisation);
        assert_eq!(intent.reference().map(OrderRef::as_str), Some("DE89-order"));
        if let Some(released) = released {
            journal.restore(released);
            assert!(journal.intents().is_empty() && journal.challenge().is_some(), "{reason:?}");
        }
    }
}

/// Answering takes the approval out without doubt: the answer's own
/// intent carries the order on. A cancel is recorded with the engine's
/// order instead ([`Journal::cancelled`]).
#[test]
fn an_answered_or_cancelled_approval_is_not_doubted_twice() {
    let mut journal = Journal::new(access("user"));
    journal.remember(approval("D1"), noon());
    journal.release(&DialogId::new("D1").unwrap(), Release::Answered, noon());
    assert!(journal.intents().is_empty());

    journal.remember(approval("D1"), noon());
    let order = order("D1", OrderStage::Authorisation);
    journal.cancelled(&DialogId::new("D1").unwrap(), Some(&order), noon());
    assert_eq!(journal.intents().len(), 1);
    assert!(journal.challenge().is_none());
}

/// A damaged order challenge is taken whatever the record holds
/// already: the record loads, and every order can be resolved.
#[test]
fn a_damaged_challenge_is_taken_into_a_full_record() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    for _ in 0..64 {
        journal.begin(&order("D1", OrderStage::Submission), noon());
    }
    journal.remember(
        StoredChallenge {
            kind: OperationKind::CreditTransfer,
            dialog: DialogId::new("D7").unwrap(),
            bytes: b"x".to_vec(),
        },
        noon(),
    );
    let record = commit(&mut journal, &state);

    let (loaded, _) = Journal::decode(&access("user"), &record, noon(), &Limits::default()).unwrap();

    assert_eq!(loaded.intents().len(), 65);
}

#[test]
fn a_failed_write_is_remembered_until_one_succeeds() {
    let state = bound_state("user");
    let mut journal = Journal::new(access("user"));
    journal.failed(store::Error::new(store::Kind::Io));
    journal.failed(store::Error::new(store::Kind::Conflict));
    assert_eq!(journal.failure().unwrap().kind(), store::Kind::Io, "the cause is kept");
    // The store is still behind: the same replacement is due.
    assert_eq!(journal.pending(&state).unwrap().expected(), None);
    commit(&mut journal, &state);
    assert!(journal.failure().is_none());
}
