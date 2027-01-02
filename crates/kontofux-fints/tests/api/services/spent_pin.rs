//! What a PIN change and a lock may still send with the PIN they were
//! signed with. Once the bank may have executed one of them, that PIN may be
//! the wrong one, and every message signed with it counts towards the bank's
//! lock [PINTAN C.1.1, C.2.2; Codes B.4 9930, 9942]: nothing more is sent,
//! neither the dialog end nor the same answer in a new dialog. A change or a
//! lock the bank certainly refused ends its dialog as every other order.

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::DialogFate;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{ChangePin, LockPin, Operation, UnlockPin};
use kontofux_fints::outcome::{DoubtReason, OrderFate};
use kontofux_fints::sca::Step;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockTanMethod, Reshape, Sca, Scenario, Target, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, login, messages, ready, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_change_in_doubt_sends_nothing_more_with_the_old_pin,
    a_lock_in_doubt_sends_nothing_more_with_the_pin,
    an_authorised_change_the_bank_aborted_is_not_given_again_with_the_old_pin,
    an_authorised_lock_the_bank_aborted_is_not_given_again_with_the_pin,
    an_approval_polled_in_a_dialog_the_bank_forgot_opens_no_new_one,
    lifting_a_lock_is_not_tried_again_in_an_ordinary_dialog,
    a_cancelled_approval_sends_nothing_more_with_the_old_pin,
    a_confirmed_lock_sends_nothing_more_with_the_locked_pin,
    a_refused_change_ends_its_dialog_with_the_old_pin,
    a_refused_change_leaves_the_open_dialog_open,
    a_wrong_tan_for_a_change_ends_its_dialog_with_the_old_pin,
    a_cancelled_tan_for_a_change_ends_its_dialog_with_the_old_pin,
);

/// Where the order runs.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// In the open dialog of the access (`execute`).
    Open,
    /// In a dialog of its own (`manage`) [PINTAN B.4.3.1].
    Alone,
}

const PLACES: [Place; 2] = [Place::Open, Place::Alone];

/// What leaves open whether the bank executed a message.
#[derive(Debug, Clone, Copy)]
enum Unknown {
    /// The answer is lost.
    Lost,
    /// The answer has no code for the order, and the bank keeps the dialog:
    /// only a warning, or for a status request (where that would mean "not
    /// approved yet") only 9050 "Teilweise fehlerhaft" [Formals B.7.5.2].
    Unclear,
}

impl Unknown {
    fn at(self, scenario: Scenario, at: At, transaction: Transaction) -> Scenario {
        match self {
            Self::Lost => scenario.fault(at, Fault::ConnectionLost(Delivery::Unknown)),
            Self::Unclear if at == At::StatusRequest => scenario.reshape(
                at,
                [
                    Reshape::Clear(Target::Segment(SegmentId::from_static("HKTAN"))),
                    Reshape::Clear(Target::Segment(transaction.segment())),
                    Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
                ],
            ),
            Self::Unclear => scenario.fault(at, Fault::WithoutOrderCodes),
        }
    }
}

/// An access of a bank of `scenario`, in a dialog for [`Place::Open`].
fn access_at<F: Flavour>(
    scenario: Scenario,
    place: Place,
) -> (MockBank, F::Access<kontofux_fints::store::MemoryStore>) {
    let bank = MockBank::new(scenario);
    let mut access = ready::<F>(&bank);
    if matches!(place, Place::Open) {
        login(&mut access);
    }
    (bank, access)
}

/// Sends `op` at `place`.
fn send<D: Driver, O: Operation>(
    access: &mut D,
    place: Place,
    op: O,
) -> Result<Step<kontofux_fints::feedback::Reply<O::Output>, O>, Error> {
    match place {
        Place::Open => access.execute(&fixtures::credentials(), op),
        Place::Alone => access.manage(&fixtures::credentials(), op),
    }
}

/// Sends `op` at `place`, answers its challenge, and returns the error the
/// scenario has for it.
fn failure<D: Driver, O: Operation>(access: &mut D, place: Place, op: O) -> Error {
    match send(access, place, op) {
        Err(error) => error,
        Ok(Step::Challenge(challenge)) => {
            access.resume(&fixtures::credentials(), flow::answer(challenge)).expect_err("the scenario has a fault")
        }
        Ok(Step::Done(_)) => panic!("the scenario has a fault"),
    }
}

/// Asserts that the bank received nothing after the message `fits` names,
/// neither before the call returned nor for a dialog end that follows.
fn nothing_followed<D: Driver>(bank: &MockBank, access: &mut D, context: &str, fits: fn(&[String]) -> bool) {
    let last = |bank: &MockBank| {
        let ledger = bank.ledger();
        let message = ledger.messages().last().expect("a message");
        message.segments().iter().map(|id| id.as_str().to_owned()).collect::<Vec<_>>()
    };
    assert!(fits(&last(bank)), "{context}: the last message is {:?}", last(bank));
    let before = messages(bank);
    assert_eq!(access.dialog_state(), DialogState::Closed, "{context}");
    access.end(&fixtures::credentials()).expect("there is no dialog to end");
    assert_eq!(messages(bank), before, "{context}: nothing is sent for a dialog that is gone");
    assert_eq!(bank.ledger().refused_pins(), 0, "{context}");
}

/// Whether a message carried the order or the answer to its challenge.
fn order_or_answer(segments: &[String]) -> bool {
    let has = |id: &str| segments.iter().any(|segment| segment == id);
    has("HKPAE") || has("HKPSP") || (has("HKTAN") && !has("HKIDN"))
}

fn approval() -> MockTanMethod {
    MockTanMethod::decoupled(fixtures::decoupled_method(), "App")
}

/// Every way `transaction` is authorised, with the message a fault hits:
/// with a TAN, with an approval on another device, and without either.
fn authorisations(transaction: Transaction) -> [(&'static str, Scenario, At); 3] {
    let scenario = || Scenario::new().continue_across_dialogs(true);
    [
        ("tan", scenario().sca(transaction, Sca::Required), At::Authorisation),
        ("approval", scenario().sca(transaction, Sca::Required).tan_method(approval()), At::StatusRequest),
        ("none", scenario().sca(transaction, Sca::Exempt), At::Transaction(transaction)),
    ]
}

/// Runs `op` against every open outcome and asserts that nothing follows.
fn in_doubt_everywhere<F: Flavour, O: Operation>(transaction: Transaction, op: fn() -> O) {
    for place in PLACES {
        for outcome in [Unknown::Lost, Unknown::Unclear] {
            for (how, scenario, at) in authorisations(transaction) {
                let context = format!("{place:?} {outcome:?} {how}");
                let (bank, mut access) = access_at::<F>(outcome.at(scenario, at, transaction), place);

                let error = failure(&mut access, place, op());

                assert_eq!(error.order_fate(), OrderFate::InDoubt, "{context}: {error:?}");
                assert_ne!(error.dialog(), DialogFate::Alive, "{context}: {error:?}");
                assert_eq!(access.orders_in_doubt().len(), 1, "{context}: the order is in the record");
                nothing_followed(&bank, &mut access, &context, order_or_answer);
            }
        }
    }
}

fn a_change_in_doubt_sends_nothing_more_with_the_old_pin<F: Flavour>() {
    in_doubt_everywhere::<F, _>(Transaction::ChangePin, || ChangePin::new(&fixtures::new_pin()));
}

fn a_lock_in_doubt_sends_nothing_more_with_the_pin<F: Flavour>() {
    in_doubt_everywhere::<F, _>(Transaction::LockPin, LockPin::new);
}

/// Runs `op` at a bank that executes it and answers its authorisation with
/// 9800 alone, and asserts that the answer is not given again.
fn aborted_everywhere<F: Flavour, O: Operation>(transaction: Transaction, op: fn() -> O) {
    for place in PLACES {
        for (how, scenario, at) in authorisations(transaction) {
            let context = format!("{place:?} {how}");
            let (bank, mut access) = access_at::<F>(scenario.fault(at, Fault::AbortedAfterProcessing), place);

            let error = failure(&mut access, place, op());

            assert_ne!(error.dialog(), DialogFate::Alive, "{context}: {error:?}");
            nothing_followed(&bank, &mut access, &context, order_or_answer);
        }
    }
}

fn an_authorised_change_the_bank_aborted_is_not_given_again_with_the_old_pin<F: Flavour>() {
    // [PINTAN B.1, Formals C.1] 9800 alone says that the bank no longer
    // knows the dialog, and another order is authorised again in a new one.
    // A new dialog opens with the PIN, which the change may have replaced.
    aborted_everywhere::<F, _>(Transaction::ChangePin, || ChangePin::new(&fixtures::new_pin()));
}

fn an_authorised_lock_the_bank_aborted_is_not_given_again_with_the_pin<F: Flavour>() {
    aborted_everywhere::<F, _>(Transaction::LockPin, LockPin::new);
}

fn an_approval_polled_in_a_dialog_the_bank_forgot_opens_no_new_one<F: Flavour>() {
    // [PINTAN B.4.2.2] the user may have approved the change on the other
    // device by the time the bank forgot the dialog.
    for place in PLACES {
        let scenario = Scenario::new().tan_method(approval()).continue_across_dialogs(true);
        let (bank, mut access) = access_at::<F>(scenario, place);
        let step = send(&mut access, place, ChangePin::new(&fixtures::new_pin()));
        let challenge = flow::decoupled(step);
        bank.approve();
        bank.expire_dialogs();

        let error = access.resume(&fixtures::credentials(), challenge.poll()).unwrap_err();

        let Error::InDoubt(doubt) = &error else { panic!("{place:?}: {error:?}") };
        assert_eq!(doubt.reason(), DoubtReason::StatusUnknown);
        assert_eq!(bank.ledger().services().pin_changes(), 1, "{place:?}: the bank has the new PIN");
        nothing_followed(&bank, &mut access, &format!("{place:?}"), order_or_answer);
    }
}

fn lifting_a_lock_is_not_tried_again_in_an_ordinary_dialog<F: Flavour>() {
    // [PINTAN C.2.3] "In der Regel wird kreditinstitutsseitig nur ein
    // einziger Versuch zur Aufhebung der PIN-Sperre zugelassen": a login
    // with the locked PIN, which a new dialog needs, is refused.
    let scenario = Scenario::new().pin_locked().continue_across_dialogs(true);
    let (bank, mut access) = access_at::<F>(scenario, Place::Alone);
    let challenge = tan(send(&mut access, Place::Alone, UnlockPin::new()));
    bank.expire_dialogs();

    let error = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::DialogGone(_)), "{error:?}");
    let ledger = bank.ledger();
    let last = ledger.messages().last().expect("a message");
    assert!(last.contains("HKTAN") && !last.contains("HKIDN"), "no login followed: {:?}", last.segments());
}

fn a_cancelled_approval_sends_nothing_more_with_the_old_pin<F: Flavour>() {
    // [PINTAN B.4.2.2] the change may be approved already when the
    // application gives up: cancelling leaves it in doubt, and the dialog
    // that would be ended or kept holds a PIN that may be the old one.
    for place in PLACES {
        let (bank, mut access) = access_at::<F>(Scenario::new().tan_method(approval()), place);
        let challenge = flow::decoupled(send(&mut access, place, ChangePin::new(&fixtures::new_pin())));

        let error = access.resume(&fixtures::credentials(), challenge.cancel()).unwrap_err();

        let Error::InDoubt(doubt) = &error else { panic!("{place:?}: {error:?}") };
        assert_eq!(doubt.reason(), DoubtReason::ChallengeDropped);
        assert_eq!(error.dialog(), DialogFate::Closed, "{place:?}");
        nothing_followed(&bank, &mut access, &format!("{place:?}"), order_or_answer);
    }
}

fn a_confirmed_lock_sends_nothing_more_with_the_locked_pin<F: Flavour>() {
    // [PINTAN C.2.2] the PIN is locked from the bank's confirmation on: a
    // dialog end signed with it is an attempt with a locked PIN.
    for place in PLACES {
        let (bank, mut access) = access_at::<F>(Scenario::new(), place);

        let reply = done(send(&mut access, place, LockPin::new()));

        assert!(reply.feedback().contains(ReturnCode::EXECUTED), "{place:?}");
        assert!(reply.diagnostics().is_empty(), "{place:?}: {:?}", reply.diagnostics());
        assert_eq!(bank.ledger().services().pin_locks(), 1);
        nothing_followed(&bank, &mut access, &format!("{place:?}"), order_or_answer);
    }
}

fn declined() -> Scenario {
    Scenario::new().reject(Transaction::ChangePin, ReturnCode::new(9210).unwrap(), "Neue PIN ungültig.")
}

fn a_refused_change_ends_its_dialog_with_the_old_pin<F: Flavour>() {
    // [Formals C.4] the bank certainly has the old PIN: the dialog of its
    // own is ended as every dialog is.
    let (bank, mut access) = access_at::<F>(declined(), Place::Alone);
    let ended = bank.ledger().dialogs_ended();

    let error = failure(&mut access, Place::Alone, ChangePin::new(&fixtures::new_pin()));

    assert!(matches!(error, Error::Rejected(_)), "{error:?}");
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    assert_eq!(access.dialog_state(), DialogState::Closed);
}

fn a_refused_change_leaves_the_open_dialog_open<F: Flavour>() {
    let (bank, mut access) = access_at::<F>(declined(), Place::Open);

    let error = failure(&mut access, Place::Open, ChangePin::new(&fixtures::new_pin()));

    assert_eq!(error.dialog(), DialogFate::Alive, "{error:?}");
    assert_eq!(access.dialog_state(), DialogState::Open);
    let ended = bank.ledger().dialogs_ended();
    access.end(&fixtures::credentials()).expect("the old PIN ends the dialog");
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
}

fn a_wrong_tan_for_a_change_ends_its_dialog_with_the_old_pin<F: Flavour>() {
    let (bank, mut access) = access_at::<F>(Scenario::new(), Place::Alone);
    let ended = bank.ledger().dialogs_ended();
    let challenge = tan(send(&mut access, Place::Alone, ChangePin::new(&fixtures::new_pin())));

    let wrong = kontofux_fints::types::Tan::new("000000".to_owned());
    let error = access.resume(&fixtures::credentials(), challenge.answer(wrong)).unwrap_err();

    assert!(matches!(error, Error::WrongTan(_)), "{error:?}");
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
}

fn a_cancelled_tan_for_a_change_ends_its_dialog_with_the_old_pin<F: Flavour>() {
    // A change whose TAN was never sent is certainly not executed.
    let (bank, mut access) = access_at::<F>(Scenario::new(), Place::Alone);
    let ended = bank.ledger().dialogs_ended();
    let challenge = tan(send(&mut access, Place::Alone, ChangePin::new(&fixtures::new_pin())));

    let error = access.resume(&fixtures::credentials(), challenge.cancel()).unwrap_err();

    assert!(matches!(error, Error::Cancelled), "{error:?}");
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    assert_eq!(bank.ledger().refused_pins(), 0);
}
