//! A driver with a store persists by itself, at the persistence points of
//! ARCHITECTURE §11.1, and keeps the store's contract: one record per
//! access, compare-and-swap, memory never behind the store.

use kontofux_fints::Error;
use kontofux_fints::feedback::Diagnostic;
use kontofux_fints::store::{Durability, Generation, Kind, Record};
use kontofux_fints::types::UserId;
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::{MemoryStore, StoreFault};

use crate::support::flow::{self, done, transfer};
use crate::support::{Driver, Flavour};

fn decoupled(polls: u32) -> Scenario {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(polls);
    Scenario::new().tan_method(method.max_polls(None))
}

fn two_methods() -> Scenario {
    Scenario::new().tan_methods(vec![
        MockTanMethod::two_step(fixtures::tan_method(), "TAN per SMS"),
        MockTanMethod::decoupled(fixtures::decoupled_method(), "App"),
    ])
}

fn load<F: Flavour>(bank: &MockBank, store: &MemoryStore) -> F::Access<MemoryStore> {
    F::load(bank.setup(), bank, store.clone()).unwrap()
}

both_drivers!(
    the_state_is_written_after_every_answer,
    a_choice_is_written_at_the_next_persistence_point_or_by_save,
    a_writer_with_an_outdated_record_fails_with_a_conflict,
    a_write_applied_despite_its_failure_makes_later_writes_conflict,
    a_damaged_record_is_refused_and_builds_no_access,
    a_record_of_another_access_is_refused,
    a_store_that_cannot_load_builds_no_access,
    only_the_writes_an_order_depends_on_must_be_durable,
    the_status_requests_of_an_approval_need_no_durable_write,
    a_status_request_goes_out_although_its_write_failed,
);

fn the_state_is_written_after_every_answer<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut access = load::<F>(&bank, &store);

    done(access.synchronize(&fixtures::credentials()));

    assert!(access.unsaved().is_none());
    let restarted = load::<F>(&bank, &store);
    assert_eq!(restarted.state().system_id(), access.state().system_id());
    assert!(restarted.state().system_id().is_some(), "written without an explicit save");
}

fn a_choice_is_written_at_the_next_persistence_point_or_by_save<F: Flavour>() {
    let bank = MockBank::new(two_methods());
    let store = MemoryStore::new();
    let mut access = load::<F>(&bank, &store);
    done(access.synchronize(&fixtures::credentials()));
    let writes = store.writes();

    access.select_tan_method(fixtures::decoupled_method()).unwrap();
    assert_eq!(store.writes(), writes, "a decision on the state is made without I/O");
    assert!(load::<F>(&bank, &store).state().selected_tan_method().is_none());

    access.save().unwrap();
    let selected = load::<F>(&bank, &store).state().selected_tan_method().map(|method| method.id());
    assert_eq!(selected, Some(fixtures::decoupled_method()));
}

fn a_writer_with_an_outdated_record_fails_with_a_conflict<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().sca(Transaction::CreditTransfer, Sca::Exempt));
    let store = MemoryStore::new();
    let mut first = load::<F>(&bank, &store);
    let mut second = load::<F>(&bank, &store);
    flow::set_up(&mut first);

    // After an answer: the answer is delivered, the store is behind.
    let reply = done(second.synchronize(&fixtures::credentials()));
    assert!(reply.diagnostics().contains(&Diagnostic::NotSaved(Kind::Conflict)));
    assert_eq!(second.unsaved().map(|failure| failure.kind()), Some(Kind::Conflict));

    // Before an order: nothing is sent.
    flow::login(&mut second);
    let submitted = bank.ledger().submissions(Transaction::CreditTransfer);
    let error = second.execute(&fixtures::credentials(), transfer(1)).unwrap_err();
    assert!(matches!(&error, Error::Store(failure) if failure.kind() == Kind::Conflict), "{error:?}");
    assert_eq!(bank.ledger().submissions(Transaction::CreditTransfer), submitted);
}

fn a_write_applied_despite_its_failure_makes_later_writes_conflict<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut access = load::<F>(&bank, &store);
    store.inject(StoreFault::WriteApplied(Kind::Io));

    let reply = done(access.synchronize(&fixtures::credentials()));
    assert!(reply.diagnostics().contains(&Diagnostic::NotSaved(Kind::Io)));

    // Memory and store cannot be reconciled: every later write conflicts
    // until the access is loaded again (§11.1 row 16).
    let error = access.save().unwrap_err();
    assert!(matches!(&error, Error::Store(failure) if failure.kind() == Kind::Conflict), "{error:?}");
    assert!(load::<F>(&bank, &store).state().system_id().is_some(), "the store has the new record");
}

fn a_damaged_record_is_refused_and_builds_no_access<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    store.put(bank.setup().access(), Record::new(Generation::FIRST, b"not a record".to_vec()));

    let error = F::load(bank.setup(), &bank, store).err().expect("refused");

    let corrupt = matches!(&error, Error::Store(failure) if failure.kind() == Kind::Corrupt);
    assert!(corrupt || matches!(error, Error::State(_)), "{error:?}");
    assert_eq!(flow::messages(&bank), 0);
}

fn a_record_of_another_access_is_refused<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    load::<F>(&bank, &store).save().unwrap();
    let other = fixtures::setup_for(fixtures::bank_code(), UserId::new("other-user").unwrap());
    store.put(other.access(), store.record(bank.setup().access()).unwrap());

    let error = F::load(other, &bank, store).err().expect("refused");

    assert!(matches!(error, Error::WrongAccess), "{error:?}");
}

fn a_store_that_cannot_load_builds_no_access<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    store.inject(StoreFault::Load(Kind::Busy));

    let error = F::load(bank.setup(), &bank, store).err().expect("refused");

    assert!(matches!(&error, Error::Store(failure) if failure.kind() == Kind::Busy), "{error:?}");
}

fn only_the_writes_an_order_depends_on_must_be_durable<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut access = load::<F>(&bank, &store);
    flow::set_up(&mut access);
    flow::login(&mut access);
    let reading = store.durabilities();
    assert!(!reading.is_empty());
    assert!(reading.iter().all(|durability| *durability == Durability::BestEffort), "{reading:?}");

    let accepted = flow::run(&mut access, transfer(1)).unwrap();

    let order = store.durabilities().split_off(reading.len());
    assert_eq!(order.first(), Some(&Durability::Required), "the intent before the order: {order:?}");
    assert_eq!(order.last(), Some(&Durability::BestEffort), "the outcome after the answer: {order:?}");
    let id = accepted.intent().expect("an accepted order is recorded");
    assert!(access.acknowledge(id).unwrap());
    assert_eq!(store.durabilities().last(), Some(&Durability::Required), "the application asked for it");
}

fn the_status_requests_of_an_approval_need_no_durable_write<F: Flavour>() {
    let bank = MockBank::new(decoupled(5));
    let store = MemoryStore::new();
    let mut access = load::<F>(&bank, &store);
    flow::set_up(&mut access);
    flow::login(&mut access);
    let before = store.durabilities().len();

    flow::run(&mut access, transfer(1)).unwrap();

    // The record holds the order's intent or its approval at every moment,
    // and an approval given up becomes an order in doubt (§11.1 row 13a):
    // the polls add nothing a crash could lose.
    assert_eq!(bank.ledger().status_requests(), 6);
    let order = store.durabilities().split_off(before);
    let required = order.iter().filter(|durability| **durability == Durability::Required).count();
    assert_eq!(required, 1, "only the intent before the order itself: {order:?}");
}

fn a_status_request_goes_out_although_its_write_failed<F: Flavour>() {
    let bank = MockBank::new(decoupled(1));
    let store = MemoryStore::new();
    let mut access = load::<F>(&bank, &store);
    flow::set_up(&mut access);
    flow::login(&mut access);
    let credentials = fixtures::credentials();
    let challenge = flow::decoupled(access.execute(&credentials, transfer(1)));
    store.inject(StoreFault::Write(Kind::Io));

    let next = flow::challenge(access.resume(&credentials, challenge.poll()));

    assert!(next.not_sent().is_none(), "{:?}", next.not_sent());
    assert_eq!(bank.ledger().status_requests(), 1);
    // The store kept the approval: after a crash now the order would be in
    // doubt, never forgotten.
    let mut restarted = load::<F>(&bank, &store);
    assert!(restarted.pending_challenge().is_some());
    assert!(restarted.discard_challenge().unwrap());
    assert_eq!(restarted.orders_in_doubt().len(), 1);
}
