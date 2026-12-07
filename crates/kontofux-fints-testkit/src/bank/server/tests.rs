//! The mock bank driven by the library's engine, message by message.

use kontofux_fints::dialog::{Anonymous, Authenticated, Dialog, Progress};
use kontofux_fints::env::Env;
use kontofux_fints::error::{Error, ProtocolError};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::state::AccessState;
use kontofux_fints::transport::Delivery;

use crate::bank::{At, Fault, MockBank, Scenario};
use crate::env::InsecureCountingEntropy;
use crate::fixtures;

fn env(entropy: &mut InsecureCountingEntropy) -> Env<'_> {
    Env::new(fixtures::now(), entropy)
}

/// The anonymous dialog of `bank`: the state it leaves.
fn anonymous(bank: &MockBank) -> Result<AccessState, Error> {
    let mut state = AccessState::new();
    let mut entropy = InsecureCountingEntropy::default();
    let transmit = Dialog::<Anonymous>::open(&bank.setup(), &state, &mut env(&mut entropy))?;
    let answer = bank.answer(transmit.request()).map_err(Error::Transport)?;
    match transmit.receive(&answer, (), &mut state, &mut env(&mut entropy))? {
        Progress::Done(opened) => {
            let end = opened.dialog.end(&mut env(&mut entropy))?;
            let answer = bank.answer(end.request()).map_err(Error::Transport)?;
            drop(end.receive(&answer, (), &mut state, &mut env(&mut entropy))?);
            Ok(state)
        }
        other => panic!("expected the open dialog, got {other:?}"),
    }
}

#[test]
fn the_anonymous_dialog_brings_the_scenarios_parameter_data() {
    let bank = MockBank::new(Scenario::new());
    let state = anonymous(&bank).unwrap();
    let parameters = state.bank().expect("BPD");
    assert_eq!(parameters.name(), fixtures::BANK_NAME);
    assert_eq!(parameters.sepa_descriptors(), [fixtures::pain_001(), fixtures::camt_052()]);
    let ledger = bank.ledger();
    assert_eq!((ledger.anonymous_dialogs(), ledger.dialogs_ended(), ledger.messages().len()), (1, 1, 2));
}

#[test]
fn a_bank_without_anonymous_access_refuses_it() {
    let bank = MockBank::new(Scenario::new().anonymous_dialogs(false));
    let error = anonymous(&bank).unwrap_err();
    assert!(matches!(error, Error::Protocol(ProtocolError::Aborted(_))), "{error:?}");
}

#[test]
fn a_wrong_pin_ends_the_dialog_with_9942() {
    let bank = MockBank::new(Scenario::new());
    let mut state = AccessState::new();
    let mut entropy = InsecureCountingEntropy::default();
    let transmit = Dialog::<Authenticated>::synchronize(
        &bank.setup(),
        &state,
        &fixtures::wrong_credentials(),
        &mut env(&mut entropy),
    )
    .unwrap();
    let answer = bank.answer(transmit.request()).unwrap();
    let credentials = fixtures::wrong_credentials();
    let error = transmit.receive(&answer, &credentials, &mut state, &mut env(&mut entropy)).unwrap_err();
    assert!(error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::PIN_INVALID)), "{error:?}");
    assert_eq!(bank.ledger().system_ids_issued(), 0);
}

#[test]
fn a_fault_happens_once_and_a_dialog_end_fault_at_every_dialog_end() {
    let lost = Scenario::new().fault(At::Message(1), Fault::ConnectionLost(Delivery::NotSent));
    let bank = MockBank::new(lost);
    assert!(anonymous(&bank).is_err(), "the first message is lost");
    assert!(anonymous(&bank).is_ok(), "once");

    let bank = MockBank::new(Scenario::new().fault(At::DialogEnd, Fault::Garbage));
    assert!(anonymous(&bank).is_err());
    assert!(anonymous(&bank).is_err(), "every dialog end");
}
