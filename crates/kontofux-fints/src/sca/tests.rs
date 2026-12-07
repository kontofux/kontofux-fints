//! Unit tests of challenges and their answers.

use super::*;
use crate::dialog::{Login, Synchronize, Unanswered};
use crate::env::Env;
use crate::env::testing::Failing;
use crate::security::Credentials;
use crate::setup::{Product, Setup};
use crate::state::StateError;
use crate::types::{BankCode, Pin, ProductId, Timestamp, UserId};

fn setup(user: &str) -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new(user).unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

fn tan_challenge() -> TanChallenge<Login> {
    let dialog = Dialog::for_test(&setup("user"), DialogId::new("D1").unwrap());
    match Challenge::tan_for_test(dialog) {
        Challenge::Tan(challenge) => challenge,
        other => panic!("{other:?}"),
    }
}

fn resume(resume: Resume<Login>, setup: &Setup) -> Unanswered<Login> {
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let credentials = Credentials::from(Pin::new("12345".to_owned()));
    Dialog::resume(resume, setup, &credentials, &mut env).unwrap_err()
}

#[test]
fn an_answer_that_was_not_sent_becomes_the_challenge_again() {
    use crate::transport::{self, Delivery, Kind};
    let answered = tan_challenge().answer(Tan::new("123456".to_owned()));
    let mut again: Challenge<Login> = answered.into_pending().into_challenge();
    assert!(again.not_sent().is_none());
    again.set_not_sent(Error::Transport(transport::Error::new(Kind::Connect, Delivery::NotSent)));
    assert!(matches!(again.not_sent(), Some(Error::Transport(_))));
    assert_eq!(again.kind(), OperationKind::Login);
    let Challenge::Tan(again) = again else { panic!("the kind of challenge is kept") };
    assert_eq!(again.prompt().text(), "TAN für Anmeldung");
    // Answering again starts afresh.
    let answered = again.answer(Tan::new("123456".to_owned()));
    let again: Challenge<Login> = answered.into_pending().into_challenge();
    assert!(again.not_sent().is_none());
}

#[test]
fn cancelling_sends_nothing_and_hands_the_dialog_back() {
    let Unanswered::Cancelled { dialog, in_doubt } = resume(Challenge::Tan(tan_challenge()).cancel(), &setup("user"))
    else {
        panic!("a cancel");
    };
    assert_eq!((dialog.id().as_str(), dialog.next_message_number()), ("D1", 2));
    assert!(in_doubt.is_none(), "an unanswered TAN challenge authorised nothing");
}

#[test]
fn a_continuation_is_refused_by_another_access() {
    let answer = tan_challenge().answer(Tan::new("123456".to_owned()));
    let Unanswered::Refused(challenge) = resume(answer, &setup("somebody else")) else { panic!("refused") };
    assert!(matches!(challenge.not_sent(), Some(Error::WrongAccess)), "{challenge:?}");
    assert!(challenge.suspended().dialog.belongs_to(&setup("user")));
}

/// An answer that cannot be built is not lost: the challenge comes back,
/// unanswered, with the reason.
#[test]
fn an_answer_refused_before_sending_hands_the_challenge_back() {
    // Without entropy the message cannot be sealed.
    let answer = tan_challenge().answer(Tan::new("123456".to_owned()));
    let Unanswered::Refused(challenge) = resume(answer, &setup("user")) else { panic!("refused") };
    assert!(matches!(challenge.not_sent(), Some(Error::Security(_))), "{challenge:?}");
    let Challenge::Tan(challenge) = challenge else { panic!("the same kind of challenge") };
    assert_eq!(challenge.prompt().text(), "TAN für Anmeldung");
}

#[test]
fn challenges_do_not_print_what_they_show_the_user() {
    let challenge = Challenge::Tan(tan_challenge());
    assert_eq!(challenge.dialog().as_str(), "D1");
    let debug = format!("{challenge:?}");
    assert!(debug.contains("text_len") && debug.contains("Suspended"), "{debug}");
    assert!(debug.contains("not_sent: false"), "{debug}");
    assert!(!debug.contains("Anmeldung") && !debug.contains("DE89") && !debug.contains("[73"), "{debug}");

    let any = AnyChallenge::from_parts(OperationKind::Login, b"IBAN".to_vec());
    assert_eq!(format!("{any:?}"), "AnyChallenge { kind: Login, len: 4 }");
}

#[test]
fn answering_consumes_the_challenge_and_keeps_the_dialog() {
    let challenge = tan_challenge();
    assert_eq!(challenge.prompt().text(), "TAN für Anmeldung");
    let resume = challenge.answer(Tan::new("123456".to_owned()));
    assert_eq!(resume.dialog().as_str(), "D1");
    assert!(!resume.is_cancel());
    let debug = format!("{resume:?}");
    assert!(debug.contains("Tan") && !debug.contains("123456"), "{debug}");
}

#[test]
fn any_challenge_can_be_cancelled() {
    assert!(Challenge::Tan(tan_challenge()).cancel().is_cancel());
}

#[test]
fn a_step_maps_only_its_finished_value() {
    let done: Step<u8, Login> = Step::Done(2);
    assert!(matches!(done.map_done(|n| n * 2), Step::Done(4)));
    let suspended: Step<u8, Login> = Step::Challenge(Challenge::Tan(tan_challenge()));
    assert!(matches!(suspended.map_done(|n| n * 2).into_done(), Err(Challenge::Tan(_))));
}

#[test]
fn persisted_challenges_are_refused_where_they_do_not_fit() {
    let bytes = Challenge::Tan(tan_challenge()).to_bytes();
    assert!(bytes.starts_with(b"HBCIC"));
    assert_eq!(Challenge::<Synchronize>::from_bytes(&bytes).unwrap_err(), StateError::WrongKind);
    // A state is not a challenge.
    let state = crate::state::AccessState::new().to_bytes();
    assert_eq!(Challenge::<Login>::from_bytes(&state).unwrap_err(), StateError::WrongKind);
    assert_eq!(AnyChallenge::from_bytes(b"garbage").unwrap_err(), StateError::NotRecognised);
}

#[test]
fn downcasting_checks_the_operation() {
    let any = AnyChallenge::from_parts(OperationKind::Synchronize, Vec::new());
    assert_eq!(any.kind(), OperationKind::Synchronize);
    assert!(any.downcast::<Login>().is_err());
}

#[test]
fn the_order_a_request_acts_on_survives_persisting_its_challenge() {
    // A cancellation's receipt names the cancelled order; the bank answers
    // the TAN without it [Messages C.10.2.5.4.7], so the challenge keeps it
    // (section 9 of the persisted challenge).
    let mut challenge =
        Challenge::<Login>::tan_for_test(Dialog::for_test(&setup("user"), DialogId::new("D1").unwrap()));
    challenge.suspended_mut().acts_on = Some("DEBIT-2026-0001".to_owned());

    let loaded = Challenge::<Login>::from_bytes(&challenge.to_bytes()).unwrap();

    assert_eq!(loaded.suspended().acts_on.as_deref(), Some("DEBIT-2026-0001"));
    let without = Challenge::<Login>::from_bytes(&Challenge::Tan(tan_challenge()).to_bytes()).unwrap();
    assert_eq!(without.suspended().acts_on, None);
}

/// The bank's "Gültigkeitsdatum und -uhrzeit für Challenge" [PINTAN D]
/// survives persisting, and a stored challenge answers it without being
/// loaded as its operation.
#[test]
fn the_validity_of_a_challenge_is_kept_and_shown() {
    use crate::types::{Date, Time};
    let until = Timestamp::new(Date::new(2026, 12, 6).unwrap(), Time::new(14, 30, 0).unwrap());
    let mut challenge = tan_challenge();
    challenge.inner.prompt.valid_until = Some(until);
    let bytes = Challenge::Tan(challenge).to_bytes();

    let Challenge::Tan(loaded) = Challenge::<Login>::from_bytes(&bytes).unwrap() else { panic!("a TAN challenge") };

    assert_eq!(loaded.prompt().valid_until(), Some(until));
    assert_eq!(AnyChallenge::from_bytes(&bytes).unwrap().valid_until(), Some(until));
    assert_eq!(AnyChallenge::from_bytes(&Challenge::Tan(tan_challenge()).to_bytes()).unwrap().valid_until(), None);
}
