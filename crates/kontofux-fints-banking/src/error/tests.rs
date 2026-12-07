//! The facade's error keeps the protocol library's classification: every
//! case of the core error that can be built here is converted and asked the
//! same questions (docs/API.md §4.4, "a unit test per core variant guards
//! the mapping"). The cases whose payloads only the core builds (a refused
//! PIN or TAN, a rejection, an order in doubt, a gone dialog) are produced
//! by the mock bank in `tests/api/errors.rs`.

use kontofux_fints::Error as Core;
use kontofux_fints::env::EntropyError;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::SecurityError;
use kontofux_fints::error::{NotOffered, ProtocolError, SetupRequired};
use kontofux_fints::feedback::{Feedback, FeedbackSet, ReturnCode, Scope};
use kontofux_fints::limits::{LimitExceeded, LimitKind};
use kontofux_fints::outcome::Unsettled;
use kontofux_fints::state::{SetupError, StateError};
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::types::SegmentId;

use super::*;

/// Whether a facade error is the case a core error must become.
type Expected = fn(&Error) -> bool;

/// Every core case this test can build, each with the facade case it must
/// become.
fn cases() -> Vec<(Core, Expected)> {
    let segment = SegmentId::from_static("HKCCS");
    let mut aborted = FeedbackSet::new();
    aborted.push(Feedback::new(ReturnCode::NEW_SYSTEM_ID_REQUIRED, Scope::Message, "Neue Kundensystem-ID holen"));
    vec![
        (Core::Transport(transport::Error::new(Kind::Connect, Delivery::NotSent)), |e| {
            matches!(e, Error::Transport(_))
        }),
        (Core::Transport(transport::Error::new(Kind::Timeout, Delivery::Unknown)), |e| {
            matches!(e, Error::Transport(_))
        }),
        (Core::Protocol(ProtocolError::Aborted(aborted)), |e| matches!(e, Error::Protocol(_))),
        (Core::Protocol(ProtocolError::DialogMismatch), |e| matches!(e, Error::Protocol(_))),
        (Core::Limit(LimitExceeded::new(LimitKind::Pages, 3)), |e| matches!(e, Error::Limit(_))),
        (Core::Limit(LimitExceeded::new(LimitKind::Segments, 3)), |e| matches!(e, Error::Limit(_))),
        (Core::NotOffered(NotOffered::Transaction { segment }), |e| matches!(e, Error::NotOffered(_))),
        (Core::OrdersUnsettled(Unsettled::new(1, 1, 2)), |e| matches!(e, Error::OrdersUnsettled(_))),
        (Core::Setup(SetupRequired::Synchronization), |e| matches!(e, Error::Setup(_))),
        (Core::Setup(SetupRequired::TanMethod), |e| matches!(e, Error::Setup(_))),
        (Core::Choice(SetupError::NoTanMethod), |e| matches!(e, Error::Choice(_))),
        (Core::State(StateError::Corrupt), |e| matches!(e, Error::State(_))),
        (Core::Store(kontofux_fints::store::Error::new(kontofux_fints::store::Kind::Io)), |e| {
            matches!(e, Error::Store(_))
        }),
        (Core::Cancelled, |e| matches!(e, Error::Cancelled)),
        (Core::Busy, |e| matches!(e, Error::Busy)),
        (Core::WrongAccess, |e| matches!(e, Error::Other(_))),
        (Core::Security(SecurityError::Entropy(EntropyError)), |e| matches!(e, Error::Other(_))),
        (Core::Security(SecurityError::InvalidEnvelope), |e| matches!(e, Error::Other(_))),
        (Core::Invalid(EncodeError::Unrepresentable { field: "Nm", character: 'é' }), |e| {
            matches!(e, Error::Other(_))
        }),
    ]
}

#[test]
fn every_core_case_keeps_its_variant_and_classification() {
    for (core, expected) in cases() {
        let (dialog, fate, remedy) = (core.dialog(), core.order_fate(), core.remedy());
        let (feedback, retryable) = (core.feedback().cloned(), core.is_retryable());
        let label = format!("{core:?}");
        let error = Error::from(core);
        assert!(expected(&error), "{label} became {error:?}");
        assert_eq!(error.dialog(), dialog, "dialog of {label}");
        assert_eq!(error.order_fate(), fate, "order fate of {label}");
        assert_eq!(error.remedy(), remedy, "remedy of {label}");
        assert_eq!(error.feedback().cloned(), feedback, "feedback of {label}");
        assert_eq!(error.is_retryable(), retryable, "retry of {label}");
    }
}

#[test]
fn the_facades_own_cases_sent_nothing() {
    let own = [
        Error::NotLoggedIn,
        Error::Stale,
        Error::Field(FieldError::new(Field::PayeeName, FieldProblem::Missing)),
        Error::DateOutOfRange { earliest: kontofux_fints::types::Date::new(2026, 1, 3).unwrap(), latest: None },
    ];
    for error in own {
        assert_eq!(error.dialog(), DialogFate::Alive, "{error:?}");
        assert_eq!(error.order_fate(), kontofux_fints::outcome::OrderFate::NotExecuted, "{error:?}");
        assert_eq!(error.remedy(), Remedy::FixRequest, "{error:?}");
    }
}

#[test]
fn an_other_error_keeps_its_source() {
    let error = Error::from(Core::WrongAccess);
    let source = std::error::Error::source(&error).expect("the core error");
    assert_eq!(source.to_string(), Core::WrongAccess.to_string());
}

#[test]
fn errors_can_cross_threads() {
    fn send_sync<T: Send + Sync + 'static>() {}
    send_sync::<Error>();
}

#[test]
fn what_an_incomplete_result_read_is_inside() {
    let partial = kontofux_fints::feedback::Reply::new(vec![1_u8, 2]);
    let error = Incomplete::new(vec![Gap::EntriesLeftOut { count: 1 }], partial);
    assert_eq!(error.partial::<Vec<u8>>().map(|reply| reply.value().len()), Some(2));
    assert!(error.partial::<String>().is_none(), "another type");
    let error = error.into_partial::<String>().unwrap_err();
    assert_eq!(error.into_partial::<Vec<u8>>().unwrap().into_value(), [1, 2]);
}
