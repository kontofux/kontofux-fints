//! Unit tests of [`super`]: the classification of every variant.

use super::*;
use crate::feedback::{Feedback, FeedbackSet, ReturnCode, Scope};
use crate::limits::LimitKind;
use crate::outcome::{DoubtReason, OrderFate};
use crate::transport::{Delivery, Kind};
use crate::types::SegmentId;

fn transport(kind: Kind, delivery: Delivery) -> transport::Error {
    transport::Error::new(kind, delivery)
}

fn rejection() -> Rejection {
    Rejection::new(FeedbackSet::new(), Vec::new())
}

fn refusal() -> Refusal {
    Refusal::new(vec![ReturnCode::PIN_INVALID], FeedbackSet::new())
}

fn doubt(reason: DoubtReason) -> Error {
    Error::InDoubt(InDoubt::new(reason))
}

#[test]
fn the_dialog_survives_what_never_reached_or_only_declined() {
    let alive = [
        Error::Rejected(rejection()),
        Error::WrongTan(TanRefusal::new(TanProblem::Wrong, FeedbackSet::new(), false)),
        Error::NotOffered(NotOffered::Transaction { segment: SegmentId::new("HKSAL").unwrap() }),
        Error::Setup(SetupRequired::TanMethod),
        Error::Cancelled,
        Error::Busy,
        Error::WrongAccess,
        Error::Store(store::Error::new(store::Kind::Io)),
        Error::Limit(LimitExceeded::new(LimitKind::Pages, 3)),
        Error::OrdersUnsettled(crate::outcome::Unsettled::new(30, 2, 32)),
        // Nothing left the machine: the message number is not consumed.
        Error::Transport(transport(Kind::Connect, Delivery::NotSent)),
    ];
    for error in alive {
        assert_eq!(error.dialog(), DialogFate::Alive, "{error}");
    }
}

#[test]
fn the_dialog_is_closed_or_unknown_after_a_broken_exchange() {
    assert_eq!(Error::Transport(transport(Kind::Timeout, Delivery::Unknown)).dialog(), DialogFate::Unknown);
    assert_eq!(doubt(DoubtReason::NoAnswer).dialog(), DialogFate::Unknown);
    assert_eq!(doubt(DoubtReason::AnswerOpen).dialog(), DialogFate::Closed, "the drivers end it");
    assert_eq!(Error::from(WireError::Misuse).dialog(), DialogFate::Closed);
    assert_eq!(Error::Limit(LimitExceeded::new(LimitKind::MessageLen, 1)).dialog(), DialogFate::Closed);
    assert_eq!(Error::Rejected(rejection().ending_dialog()).dialog(), DialogFate::Closed);
    assert_eq!(Error::WrongPin(refusal()).dialog(), DialogFate::Closed);
    assert_eq!(Error::DialogGone(DialogGone::new(FeedbackSet::new(), true)).dialog(), DialogFate::Closed);
}

#[test]
fn only_an_order_in_doubt_is_in_doubt() {
    // docs/API.md §4.1, invariant 2: no other variant means "in doubt".
    for reason in [DoubtReason::NoAnswer, DoubtReason::AnswerOpen, DoubtReason::StatusUnknown] {
        assert_eq!(doubt(reason).order_fate(), OrderFate::InDoubt);
    }
    let not_executed = [
        Error::Rejected(rejection()),
        Error::WrongPin(refusal()),
        Error::AccessLocked(refusal()),
        Error::WrongTan(TanRefusal::new(TanProblem::TimedOut, FeedbackSet::new(), true)),
        Error::DialogGone(DialogGone::new(FeedbackSet::new(), true)),
        Error::Transport(transport(Kind::Timeout, Delivery::Unknown)),
        Error::Cancelled,
        Error::OrdersUnsettled(crate::outcome::Unsettled::new(30, 2, 32)),
    ];
    for error in not_executed {
        assert_eq!(error.order_fate(), OrderFate::NotExecuted, "{error}");
    }
}

#[test]
fn only_a_status_request_in_doubt_is_repeated_where_the_bank_forgot_the_dialog() {
    // [PINTAN B.1] a PIN change or a lock the bank answered with 9800 alone
    // has the same cause, and its answer is never given again.
    let gone = || Error::DialogGone(DialogGone::new(FeedbackSet::new(), true));
    let in_doubt = |reason| Error::InDoubt(InDoubt::new(reason).with_cause(gone()));
    assert!(gone().is_dialog_gone());
    assert!(in_doubt(DoubtReason::StatusUnknown).is_dialog_gone());
    assert!(!in_doubt(DoubtReason::AnswerOpen).is_dialog_gone());
    assert_eq!(in_doubt(DoubtReason::AnswerOpen).remedy(), Remedy::Settle);
}

#[test]
fn every_variant_has_a_remedy_for_the_user_interface() {
    let cases = [
        (Error::WrongPin(refusal()), Remedy::AskForPin),
        (Error::AccessLocked(refusal()), Remedy::ContactBank),
        (Error::NewLoginData(refusal()), Remedy::UpdateLoginData),
        (Error::WrongTan(TanRefusal::new(TanProblem::Wrong, FeedbackSet::new(), false)), Remedy::AskForTan),
        (Error::Rejected(rejection()), Remedy::CheckAccount),
        (doubt(DoubtReason::AnswerOpen), Remedy::Settle),
        (Error::Setup(SetupRequired::Synchronization), Remedy::Resynchronize),
        (Error::Setup(SetupRequired::TanMethod), Remedy::ChooseTanMethod),
        (Error::Transport(transport(Kind::Connect, Delivery::NotSent)), Remedy::RetryLater),
        (Error::WrongAccess, Remedy::FixRequest),
    ];
    for (error, remedy) in cases {
        assert_eq!(error.remedy(), remedy, "{error}");
    }
}

#[test]
fn only_unsent_transient_failures_are_retryable() {
    assert!(Error::Transport(transport(Kind::Connect, Delivery::NotSent)).is_retryable());
    assert!(Error::Transport(transport(Kind::Timeout, Delivery::NotSent)).is_retryable());
    assert!(!Error::Transport(transport(Kind::Timeout, Delivery::Unknown)).is_retryable());
    assert!(!Error::Transport(transport(Kind::Tls, Delivery::NotSent)).is_retryable());
    assert!(!doubt(DoubtReason::NoAnswer).is_retryable());
    assert!(!Error::Cancelled.is_retryable());
}

#[test]
fn return_codes_and_sources_stay_reachable() {
    let code = ReturnCode::new(9210).unwrap();
    let feedback: FeedbackSet =
        [Feedback::new(code, Scope::Segment { number: 3 }, "Auftrag abgelehnt")].into_iter().collect();
    let error = Error::from(Rejection::new(feedback.clone(), Vec::new()));
    assert!(error.feedback().unwrap().contains(code));
    assert!(error.deviations().is_empty());
    assert_eq!(error.to_string(), "the bank rejected the order: 9210 Auftrag abgelehnt");

    // A doubt keeps its cause as the source, and the cause's codes.
    let cause = Error::Protocol(ProtocolError::Undecided(feedback));
    let error = Error::InDoubt(InDoubt::new(DoubtReason::AnswerOpen).with_cause(cause));
    assert!(std::error::Error::source(&error).is_some());
    assert!(error.feedback().unwrap().contains(code));
    let lost = Error::InDoubt(
        InDoubt::new(DoubtReason::NoAnswer).with_cause(Error::Transport(transport(Kind::Io, Delivery::Unknown))),
    );
    assert!(lost.feedback().is_none(), "no answer, no codes");
}

#[test]
fn new_login_data_names_the_new_ids() {
    // [Codes C.6] 3072: P1 user id, P2 customer id, P3 login name.
    let feedback: FeedbackSet = [Feedback::new(ReturnCode::NEW_LOGIN_DATA, Scope::Message, "Neue Anmeldedaten")
        .with_parameters(vec!["newuser".to_owned(), "newcustomer".to_owned()])]
    .into_iter()
    .collect();
    let refusal = Refusal::new(vec![ReturnCode::NEW_LOGIN_DATA], feedback);
    assert_eq!(refusal.new_user_id().unwrap().as_str(), "newuser");
    assert_eq!(refusal.new_customer_id().unwrap().as_str(), "newcustomer");
    assert_eq!(refusal.new_login_name(), None);
}
