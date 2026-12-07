//! Unit tests of the machine with scripted effects: no transport, no store,
//! stand-in requests of the engine (docs/API.md §7). Each test performs the
//! effects of one step chain and checks what the record says at each
//! point; the consumer contract with a mock bank is `tests/api`.

use std::collections::VecDeque;

use super::exchange::{Driven, Fate, Halt, Options, Storable, exchange};
use super::*;
use crate::dialog::{Authenticated, Dialog, Exec, OrderIntent, OrderStage, Unanswered};
use crate::error::ProtocolError;
use crate::journal::{Intent, IntentId};
use crate::op::{CreditTransfer, OperationKind};
use crate::outcome::DoubtReason;
use crate::sca::{Challenge, Resume};
use crate::security::Credentials;
use crate::setup::Product;
use crate::store::Kind;
use crate::transport::{self, Delivery};
use crate::types::{BankCode, DialogId, Pin, ProductId, Tan, UserId};

fn setup() -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

fn machine() -> Machine {
    MachineBuilder::new(setup()).build(crate::env::Set::new(crate::env::testing::Counting::default()))
}

fn dialog(id: &str) -> Dialog<Authenticated> {
    Dialog::for_test(&setup(), DialogId::new(id).unwrap())
}

fn credentials() -> Credentials {
    Credentials::from(Pin::new("12345".to_owned()))
}

fn order() -> Transmit<Exec<CreditTransfer>> {
    Transmit::executing_for_test(dialog("D1"), Some(OrderStage::Submission))
}

/// The TAN answer to a TAN challenge.
fn answer(challenge: Challenge<CreditTransfer>) -> Resume<CreditTransfer> {
    match challenge {
        Challenge::Tan(challenge) => challenge.answer(Tan::new("123456".to_owned())),
        other => other.cancel(),
    }
}

fn lost(delivery: Delivery) -> Result<Vec<u8>, transport::Error> {
    Err(transport::Error::new(transport::Kind::Timeout, delivery))
}

/// What a step chain did, in order.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Sent,
    Wrote(Vec<Intent>),
}

/// Performs the effects of `next`: each request gets the next of `answers`,
/// each write the next of `writes` (`Ok` once they are used up).
fn perform<T>(
    m: &mut Machine,
    mut next: Next<'_, T>,
    answers: impl IntoIterator<Item = Result<Vec<u8>, transport::Error>>,
    writes: impl IntoIterator<Item = Result<(), store::Error>>,
) -> (T, Vec<Seen>) {
    let (mut answers, mut writes): (VecDeque<_>, VecDeque<_>) =
        (answers.into_iter().collect(), writes.into_iter().collect());
    let mut seen = Vec::new();
    loop {
        next = match next {
            Next::Ready(value) => return (value, seen),
            Next::Send(request, then) => {
                seen.push(Seen::Sent);
                let answer = answers.pop_front().unwrap_or_else(|| lost(Delivery::NotSent));
                then(m, request, answer)
            }
            Next::Persist(write, then) => {
                let now = m.clock.now();
                let (journal, _) =
                    crate::journal::Journal::decode(m.access(), write.record(), now, m.setup.limits()).unwrap();
                seen.push(Seen::Wrote(journal.intents().to_vec()));
                let done = writes.pop_front().unwrap_or(Ok(()));
                then(m, write, done)
            }
        };
    }
}

fn error<F: crate::dialog::Flow>(driven: Driven<F>) -> Error {
    match driven {
        Err(halt) => halt.into_error(),
        Ok(_) => panic!("expected the exchange to fail"),
    }
}

#[test]
fn an_order_is_written_ahead_and_a_lost_answer_leaves_it_in_doubt() {
    let mut m = machine();
    let credentials = credentials();
    let next = exchange(&mut m, order(), &credentials, Options::default());

    let (driven, seen) = perform(&mut m, next, [lost(Delivery::Unknown)], []);

    let [Seen::Wrote(ahead), Seen::Sent, Seen::Wrote(after)] = seen.as_slice() else { panic!("{seen:?}") };
    assert_eq!(ahead[0].doubt(), Some(DoubtReason::Interrupted), "what a crash would leave");
    assert_eq!(after[0].doubt(), Some(DoubtReason::NoAnswer));
    let Error::InDoubt(doubt) = error(driven) else { panic!("in doubt") };
    assert_eq!(doubt.intent(), Some(ahead[0].id()));
    assert_eq!(m.orders_in_doubt().len(), 1);
}

#[test]
fn an_order_whose_intent_cannot_be_written_is_not_sent() {
    let mut m = machine();
    let credentials = credentials();
    let next = exchange(&mut m, order(), &credentials, Options::default());

    let (driven, seen) = perform(&mut m, next, [], [Err(store::Error::new(Kind::Io))]);

    assert!(!seen.contains(&Seen::Sent), "{seen:?}");
    assert!(matches!(driven, Err(Halt::Unsent(_, Error::Store(_)))));
    assert!(m.orders_in_doubt().is_empty());
}

#[test]
fn a_request_without_an_order_is_sent_without_a_write_ahead() {
    let mut m = machine();
    let request = Transmit::<Exec<CreditTransfer>>::executing_for_test(dialog("D1"), None);
    let credentials = credentials();
    let next = exchange(&mut m, request, &credentials, Options::default());

    let (_, seen) = perform(&mut m, next, [lost(Delivery::NotSent)], []);

    assert_eq!(seen.first(), Some(&Seen::Sent));
}

/// What nothing left the machine for is as it was: the stored challenge
/// that the answer would have taken out is back, the intent gone.
#[test]
fn an_answer_that_never_left_restores_the_record() {
    let mut m = machine();
    let challenge = Challenge::<CreditTransfer>::tan_for_test(dialog("D1"));
    let now = m.clock.now();
    m.journal.remember(challenge.stored().unwrap(), now);
    let answer = Transmit::answering_for_test(answer(challenge), Some(OrderStage::Authorisation));
    let credentials = credentials();
    let next = exchange(&mut m, answer, &credentials, Options::default());

    let (driven, seen) = perform(&mut m, next, [lost(Delivery::NotSent)], []);

    assert!(matches!(seen.first(), Some(Seen::Wrote(ahead)) if ahead.len() == 1));
    assert!(matches!(driven, Err(Halt::Unsent(_, Error::Transport(_)))));
    assert!(m.orders_in_doubt().is_empty());
    assert!(m.pending_challenge().is_some(), "the challenge can be answered again");
}

/// A future dropped while its request is in flight drops the continuation;
/// the record keeps the order as interrupted (API.md §7, cancellation).
#[test]
fn an_interrupted_request_leaves_its_order_in_doubt() {
    let mut m = machine();
    let credentials = credentials();
    let next = exchange(&mut m, order(), &credentials, Options::default());
    let Next::Persist(write, then) = next else { panic!("the intent is written first") };
    let next = then(&mut m, write, Ok(()));
    let Next::Send(_, continuation) = next else { panic!("then the order is sent") };

    drop(continuation);

    let [intent] = m.orders_in_doubt() else { panic!("one order in doubt") };
    assert_eq!(intent.doubt(), Some(DoubtReason::Interrupted));
}

fn previous_doubt(m: &mut Machine) -> IntentId {
    let order =
        OrderIntent::new(OperationKind::CreditTransfer, OrderStage::StatusRequest, DialogId::new("D0").unwrap(), 4);
    let now = m.clock.now();
    m.journal.doubt(&order, DoubtReason::StatusUnknown, now)
}

/// The rejection of an answer given again in a new dialog
/// says nothing about the first attempt.
#[test]
fn a_refused_repeat_keeps_the_earlier_doubt_and_says_so() {
    let mut m = machine();
    let previous = previous_doubt(&mut m);
    let mut progress: Result<Progress<Exec<CreditTransfer>>, Error> =
        Err(Error::Protocol(ProtocolError::Aborted(crate::feedback::FeedbackSet::new())));

    m.superseded(previous, Fate::NotExecuted, &mut progress);

    let Err(Error::InDoubt(doubt)) = &progress else { panic!("{progress:?}") };
    assert_eq!((doubt.intent(), doubt.reason()), (Some(previous), DoubtReason::StatusUnknown));
    assert!(matches!(doubt.cause(), Some(Error::Protocol(_))), "the refusal is the cause");
    assert_eq!(m.orders_in_doubt().len(), 1);
}

#[test]
fn a_repeat_that_carries_the_order_on_replaces_the_earlier_doubt() {
    for fate in [Fate::Accepted, Fate::Pending, Fate::InDoubt(DoubtReason::NoAnswer)] {
        let mut m = machine();
        let previous = previous_doubt(&mut m);
        let mut progress: Result<Progress<Exec<CreditTransfer>>, Error> = Err(Error::Cancelled);

        m.superseded(previous, fate, &mut progress);

        assert!(m.orders_in_doubt().is_empty(), "{fate:?}");
    }
}

#[test]
fn the_access_owns_one_dialog() {
    let mut m = machine();
    assert_eq!(m.dialog_state(), DialogState::Closed);
    m.vacant().unwrap();
    m.keep_open(dialog("D1"));
    assert_eq!(m.dialog_state(), DialogState::Open);
    assert!(matches!(m.vacant(), Err(Error::Busy)));

    let open = m.take_open().unwrap();
    assert!(matches!(m.take_open(), Err(Error::Busy)), "a request is in flight");
    let mut challenge = Challenge::<CreditTransfer>::tan_for_test(open);
    m.suspend(&mut challenge, None);
    assert_eq!(m.dialog_state(), DialogState::Suspended);

    drop(challenge);
    assert_eq!(m.dialog_state(), DialogState::Closed, "the dialog went with its challenge");
    m.vacant().unwrap();
}

#[test]
fn only_the_awaited_answer_is_admitted() {
    let mut m = machine();
    let mut held = Challenge::<CreditTransfer>::tan_for_test(dialog("D1"));
    m.suspend(&mut held, None);
    let copy = Challenge::<CreditTransfer>::from_bytes(&held.to_bytes()).unwrap();

    assert!(matches!(m.claim(&answer(copy)), Err(Error::Busy)), "a copy while the original lives");
    assert!(m.claim(&answer(held)).is_ok());
}

#[test]
fn a_cancelled_answer_hands_the_dialog_back_and_records_an_approval() {
    let challenge = Challenge::<CreditTransfer>::decoupled_for_test(dialog("D1"));
    let mut env_entropy = crate::env::testing::Failing;
    let mut env = crate::env::Env::new(crate::types::Timestamp::EPOCH, &mut env_entropy);
    let Err(Unanswered::Cancelled { dialog, in_doubt }) =
        Dialog::<Authenticated>::resume(challenge.cancel(), &setup(), &credentials(), &mut env)
    else {
        panic!("a cancel")
    };
    assert_eq!(dialog.id().as_str(), "D1");
    assert_eq!(in_doubt.map(|order| order.stage()), Some(OrderStage::Authorisation));
}
