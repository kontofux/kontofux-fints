//! Unit tests of the engine's bookkeeping, and the stand-ins of engine
//! values that the drivers' unit tests use.

use std::marker::PhantomData;
use std::sync::Arc;

use super::handle::DialogContext;
use super::transmit::Origin;
use super::*;
use crate::env::Env;
use crate::error::SetupRequired;
use crate::sca::Resume;
use crate::security::Credentials;
use crate::setup::Setup;
use crate::transport::{self, Delivery};
use crate::types::{DialogId, Protocol, TanMethodId};

impl Dialog<Authenticated> {
    /// A dialog as the bank would have opened it for `setup`.
    pub(crate) fn for_test(setup: &Setup, id: DialogId) -> Self {
        let context = DialogContext::new(setup, &AccessState::new(), None);
        let method = TanMethodId::new(912).unwrap_or(TanMethodId::ONE_STEP);
        Self::opened(id, Protocol::FinTs300, method, crate::security::SecurityMethod::Pin, Box::new(context))
    }
}

impl<O: Operation> Transmit<Exec<O>> {
    /// The order intent the engine attaches to a request of `stage`.
    fn intent_for_test(stage: Option<OrderStage>, dialog: &DialogId, message: u16) -> Option<OrderIntent> {
        stage.map(|stage| OrderIntent::new(O::KIND, stage, dialog.clone(), message))
    }

    fn for_test(order: Option<OrderIntent>, origin: Origin) -> Self {
        Self { request: b"HNSHA:5:2+1++12345'".to_vec(), order, origin, sent: None, flow: PhantomData }
    }

    /// A request as [`Dialog::execute`] will build it.
    pub(crate) fn executing_for_test(dialog: Dialog<Authenticated>, stage: Option<OrderStage>) -> Self {
        let order = Self::intent_for_test(stage, dialog.id(), dialog.next_message_number());
        Self::for_test(order, Origin::Dialog(dialog))
    }

    /// A request as [`Dialog::resume`] will build it from an answer: the
    /// order keeps the reference its challenge carries.
    pub(crate) fn answering_for_test(resume: Resume<O>, stage: Option<OrderStage>) -> Self {
        let pending = resume.into_pending();
        let order = Self::intent_for_test(stage, pending.dialog().id(), pending.dialog().next_message_number())
            .map(|order| order.with_reference(pending.reference().cloned()));
        Self::for_test(order, Origin::Answer(pending))
    }

    /// The first request of a dialog of its own.
    pub(crate) fn opening_for_test() -> Self {
        Self::for_test(None, Origin::Fresh)
    }
}

use crate::env::testing::Failing;
use crate::error::{DialogFate, NotOffered};
use crate::sca::Challenge;
use crate::setup::Product;
use crate::transport::Kind;
use crate::types::{BankCode, CustomerId, Pin, ProductId, Tan, Timestamp, UserId};

fn setup() -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

fn dialog() -> Dialog<Authenticated> {
    Dialog::for_test(&setup(), DialogId::new("D1").unwrap())
}

fn transmit(carries_order: bool) -> Transmit<Exec<TanMedia>> {
    Transmit::executing_for_test(dialog(), carries_order.then_some(OrderStage::Submission))
}

fn credentials() -> Credentials {
    Credentials::from(Pin::new("12345".to_owned()))
}

#[test]
fn an_unsynchronised_access_cannot_open_a_dialog() {
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let credentials = credentials();
    let error = Dialog::<Authenticated>::open(&setup(), &AccessState::new(), &credentials, &mut env).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
}

#[test]
fn listing_tan_media_needs_a_tan_method_but_no_medium() {
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let credentials = credentials();
    let error =
        Dialog::<Authenticated>::list_tan_media(&setup(), &AccessState::new(), &credentials, &mut env).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
}

#[test]
fn a_dialog_knows_its_access() {
    let other_user = Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("other").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap();
    let other_bank = Setup::builder(BankCode::germany("20020020").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap();
    // No customer id means the user id: both spellings are the same access.
    let explicit_customer = Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .customer(CustomerId::new("user").unwrap())
        .product(Product::new(ProductId::new("OTHER").unwrap(), "2").unwrap())
        .build()
        .unwrap();
    let other_customer = Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .customer(CustomerId::new("firm").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap();
    let dialog = dialog();
    assert!(dialog.belongs_to(&setup()));
    assert!(dialog.belongs_to(&explicit_customer));
    assert!(!dialog.belongs_to(&other_user));
    assert!(!dialog.belongs_to(&other_bank));
    assert!(!dialog.belongs_to(&other_customer));
    assert!(!format!("{dialog:?}").contains("\"user\""), "the user id is personal data");
}

#[test]
fn an_unsynchronised_access_cannot_list_tan_media_or_open_a_dialog_of_another_state() {
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let error =
        Dialog::<Authenticated>::list_tan_media(&setup(), &AccessState::new(), &credentials(), &mut env).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
}

#[test]
fn a_refused_request_hands_the_dialog_back() {
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let credentials = credentials();
    let refused = dialog().execute(TanMedia::all(), &AccessState::new(), &credentials, &mut env).unwrap_err();
    assert_eq!(refused.error().dialog(), DialogFate::Alive);
    let (dialog, _error) = refused.into_parts();
    assert_eq!((dialog.id().as_str(), dialog.next_message_number()), ("D1", 2));
    assert_eq!(dialog.protocol(), Protocol::FinTs300);
}

#[test]
fn a_lost_order_is_in_doubt_and_everything_else_is_a_transport_error() {
    let lost = || transport::Error::new(Kind::Timeout, Delivery::Unknown);
    let unsent = || transport::Error::new(Kind::Connect, Delivery::NotSent);
    let in_doubt = transmit(true).transport_failed(lost());
    let Error::InDoubt(doubt) = &in_doubt else { panic!("expected in doubt, got {in_doubt:?}") };
    assert_eq!(doubt.reason(), crate::outcome::DoubtReason::NoAnswer);
    assert!(matches!(doubt.cause(), Some(Error::Transport(_))));
    assert!(matches!(transmit(true).transport_failed(unsent()), Error::Transport(_)));
    assert!(matches!(transmit(false).transport_failed(lost()), Error::Transport(_)));
}

#[test]
fn a_request_that_never_left_gives_back_what_it_was_built_from() {
    // An operation: the dialog, with the message number unconsumed.
    let request = transmit(true);
    assert_eq!(request.dialog().unwrap().as_str(), "D1");
    let order = request.order().unwrap().clone();
    assert_eq!((order.kind(), order.stage()), (OperationKind::TanMedia, OrderStage::Submission));
    assert_eq!((order.dialog().as_str(), order.message_number()), ("D1", 2));
    let Unsent::Dialog(dialog) = request.unsent() else { panic!("expected the dialog") };
    assert_eq!((dialog.id().as_str(), dialog.next_message_number()), ("D1", 2));

    // An answer: the challenge, unanswered again.
    let Challenge::Tan(challenge) = Challenge::<TanMedia>::tan_for_test(dialog) else { panic!() };
    let answer = challenge.answer(Tan::new("123456".to_owned()));
    let request = Transmit::answering_for_test(answer, Some(OrderStage::Authorisation));
    assert_eq!(request.order().unwrap().stage(), OrderStage::Authorisation);
    let Unsent::Challenge(challenge) = request.unsent() else { panic!("expected the challenge") };
    assert_eq!(challenge.dialog().as_str(), "D1");
    assert!(matches!(challenge, Challenge::Tan(_)) && challenge.not_sent().is_none());

    // The first message of a dialog: nothing.
    let request = Transmit::<Exec<TanMedia>>::opening_for_test();
    assert!(request.dialog().is_none() && request.order().is_none());
    assert!(matches!(request.unsent(), Unsent::Nothing));
}

#[test]
fn a_state_of_another_access_is_refused_before_anything_is_built() {
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let other = Setup::builder(BankCode::germany("20020020").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap();
    let mut state = AccessState::new();
    assert!(state.bind(setup().access()));
    let wrong = |error: Error| matches!(error, Error::WrongAccess);
    assert!(wrong(Dialog::<Anonymous>::open(&other, &state, &mut env).unwrap_err()));
    assert!(wrong(Dialog::<Authenticated>::open(&other, &state, &credentials(), &mut env).unwrap_err()));
    assert!(wrong(Dialog::<Authenticated>::synchronize(&other, &state, &credentials(), &mut env).unwrap_err()));
    assert!(wrong(Dialog::<Authenticated>::list_tan_media(&other, &state, &credentials(), &mut env).unwrap_err()));
    // Its own access gets as far as the entropy source: sealing needs it.
    let error = Dialog::<Authenticated>::synchronize(&setup(), &state, &credentials(), &mut env).unwrap_err();
    assert!(matches!(error, Error::Security(_)), "{error}");
}

#[test]
fn persisted_kinds_and_stages_have_stable_numbers() {
    for (kind, code) in OperationKind::CODES {
        assert_eq!((kind.code(), OperationKind::from_code(code)), (code, Some(kind)));
    }
    for (stage, code) in OrderStage::CODES {
        assert_eq!((stage.code(), OrderStage::from_code(code)), (code, Some(stage)));
    }
    assert_eq!(OperationKind::CreditTransfer.code(), 7);
    assert_eq!(OperationKind::from_code(0), None);
    assert_eq!(OrderStage::from_code(9), None);
}

/// Every kind whose request changes something at the bank is an order,
/// the TAN-media and TAN-generator transactions included: the one
/// definition the engine, the challenges and the record use.
#[test]
fn exactly_the_kinds_that_change_something_at_the_bank_are_orders() {
    use OperationKind as K;
    let orders = [
        K::CreditTransfer,
        K::InternalTransfer,
        K::ScheduledTransfer,
        K::ModifyScheduledTransfer,
        K::DeleteScheduledTransfer,
        K::SuspendStandingOrder,
        K::BatchTransfer,
        K::Custom,
        K::CreateStandingOrder,
        K::ModifyStandingOrder,
        K::DeleteStandingOrder,
        K::DirectDebit,
        K::BatchDirectDebit,
        K::ModifyDirectDebit,
        K::CancelDirectDebit,
        K::CancelDebitBatch,
        K::ReturnDirectDebit,
        K::AddTrustedPayee,
        K::ChangeTrustedPayee,
        K::RemoveTrustedPayee,
        K::CreateExemptionOrder,
        K::ChangeExemptionOrder,
        K::DeleteExemptionOrder,
        K::ChangePin,
        K::LockPin,
        K::UnlockPin,
        K::RegisterMobile,
        K::ActivateMobile,
        K::ChangeMobile,
        K::RemoveTanMedium,
        K::ActivateTanGenerator,
        K::SynchronizeTanGenerator,
        K::SecuritiesOrder,
        K::ChangeSecuritiesOrder,
        K::CancelSecuritiesOrder,
    ];
    for (kind, _) in OperationKind::CODES {
        assert_eq!(kind.is_order(), orders.contains(&kind), "{kind:?}");
    }
}

#[test]
fn a_dialog_is_marked_by_the_driver_that_opened_it() {
    let (seat, other) = (Arc::new(()), Arc::new(()));
    let mut dialog = dialog();
    assert!(!dialog.holds(&seat));
    dialog.occupy(&seat);
    assert!(dialog.holds(&seat) && !dialog.holds(&other));
    assert_eq!(Arc::strong_count(&seat), 2);
    drop(dialog);
    assert_eq!(Arc::strong_count(&seat), 1);
}

#[test]
fn a_request_is_not_printed() {
    let transmit = transmit(true);
    assert_eq!(transmit.request().len(), 19);
    assert!(!format!("{transmit:?}").contains("12345"));
}

/// A TAN challenge of an order in dialog `D1`, answered.
fn answered_order() -> Resume<TanMedia> {
    let Challenge::Tan(challenge) = Challenge::<TanMedia>::tan_for_test(dialog()) else { panic!("a TAN challenge") };
    challenge.answer(Tan::new("123456".to_owned()))
}

#[test]
fn an_answer_moves_to_another_dialog_only_where_the_bank_allows_it() {
    // [PINTAN B.1] "Über einen BPD-Parameter wird gesteuert, ob zeitversetztes
    // / dialogübergreifendes Arbeiten erlaubt ist": a state without the
    // bank's HITANS allows nothing, and the new dialog is handed back.
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let fresh = Dialog::for_test(&setup(), DialogId::new("D2").unwrap());

    let refused = fresh.continue_in(answered_order(), &AccessState::new(), &credentials(), &mut env).unwrap_err();

    assert!(matches!(refused.error(), Error::NotOffered(NotOffered::NotAllowed { .. })), "{:?}", refused.error());
    assert_eq!(refused.into_parts().0.id().as_str(), "D2");
}

#[test]
fn an_answer_never_moves_to_a_dialog_of_another_access() {
    let other = Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("other").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap();
    let mut entropy = Failing;
    let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
    let foreign = Dialog::for_test(&other, DialogId::new("D2").unwrap());

    let refused = foreign.continue_in(answered_order(), &AccessState::new(), &credentials(), &mut env).unwrap_err();

    assert!(matches!(refused.error(), Error::WrongAccess), "{:?}", refused.error());
}

/// Fills with zeros: enough to seal a message in a unit test.
struct Zeros;

impl crate::env::Entropy for Zeros {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), crate::env::EntropyError> {
        bytes.fill(0);
        Ok(())
    }
}

/// The record of a signed dialog end in dialog `D1`: `HNSHK` is segment 2,
/// `HKEND` 3, `HNSHA` 4.
fn signed_end() -> build::Sent {
    let mut entropy = Zeros;
    let mut env = crate::env::Env::new(Timestamp::EPOCH, &mut entropy);
    build::signed_end(&dialog(), &credentials(), &mut env).unwrap().sent
}

/// Return codes: `(code, None)` for the message, `(code, Some(n))` for
/// customer segment `n`.
type Codes<'a> = &'a [(u16, Option<u16>)];

fn codes(entries: Codes<'_>) -> crate::feedback::FeedbackSet {
    use crate::feedback::{Feedback, ReturnCode, Scope};
    entries
        .iter()
        .map(|&(code, segment)| {
            let scope = segment.map_or(Scope::Message, |number| Scope::Segment { number });
            Feedback::new(ReturnCode::new(code).unwrap(), scope, "Text")
        })
        .collect()
}

/// How the credentials of `sent` were refused, if they were.
fn refusal_of(entries: Codes<'_>, sent: &build::Sent) -> Option<&'static str> {
    answer::credentials_refused(&codes(entries), sent).map(|error| match error {
        Error::WrongPin(_) => "wrong PIN",
        Error::AccessLocked(_) => "locked",
        other => panic!("not a refusal of the credentials: {other:?}"),
    })
}

#[test]
fn refused_credentials_are_told_apart_by_their_codes() {
    // [Codes B.4] 9942 "PIN ungültig" and 9340 "Signatur fehlerhaft" at any
    // scope (hbci4java and AqHBCI treat them so), 9930
    // "Ihre PIN ist gesperrt", 9931 "Sperrung des Kontos nach %1
    // Fehlversuchen", 9910; [Codes B.3] 3938 "Zugang vorläufig gesperrt";
    // [Formals B.7.5.2] an error for the signature head or tail rejects the
    // whole message.
    let sent = signed_end();
    assert_eq!(sent.signature_tail, Some(4));
    let cases: &[(Codes<'_>, _)] = &[
        (&[(9050, None), (9800, None), (9942, Some(4))], Some("wrong PIN")),
        (&[(9942, None)], Some("wrong PIN")),
        (&[(9050, None), (9942, Some(3))], Some("wrong PIN")),
        (&[(9340, None)], Some("wrong PIN")),
        (&[(9050, None), (9340, Some(3))], Some("wrong PIN")),
        (&[(9910, None)], Some("wrong PIN")),
        (&[(9050, None), (9110, Some(4))], Some("wrong PIN")),
        (&[(9930, None)], Some("locked")),
        (&[(9050, None), (9930, Some(3))], Some("locked")),
        (&[(9050, None), (9942, Some(4)), (9931, None)], Some("locked")),
        (&[(10, None), (3938, None)], Some("locked")),
        // An error for the order is no credentials problem.
        (&[(9050, None), (9210, Some(3))], None),
        (&[(9800, None)], None),
    ];
    for (entries, expected) in cases {
        assert_eq!(refusal_of(entries, &sent), *expected, "{entries:?}");
    }
}

#[test]
fn a_wrong_new_pin_of_a_pin_change_is_no_credentials_problem() {
    // [Codes B.4] 9942 "neue PIN ungültig", "Neue PIN zu kurz" for HKPAE
    // [PINTAN C.1.1]: the old PIN was accepted.
    let mut sent = signed_end();
    sent.authorised = crate::types::SegmentId::from_static("HKPAE");
    sent.parts = vec![3];
    assert_eq!(refusal_of(&[(9050, None), (9942, Some(3))], &sent), None);
    assert_eq!(refusal_of(&[(9050, None), (9942, Some(4))], &sent), Some("wrong PIN"));
}

#[test]
fn an_error_about_the_tan_in_the_signature_tail_is_no_credentials_problem() {
    // [Codes B.4] 9941 "TAN ungültig" (Bezug Element: the TAN, which a
    // message with HKTAN process 2 carries in HNSHA [PINTAN B.9.7]).
    use crate::v3::segment::pintan::TanProcess;
    let mut sent = signed_end();
    sent.hktan = Some(build::SentTan { number: 3, version: 7, process: TanProcess::Two });
    for code in [9941, 9943, 9951] {
        assert!(answer::credentials_refused(&codes(&[(9050, None), (code, Some(4))]), &sent).is_none(), "{code}");
    }
    sent.hktan = None;
    assert!(answer::credentials_refused(&codes(&[(9050, None), (9941, Some(4))]), &sent).is_some());
}
