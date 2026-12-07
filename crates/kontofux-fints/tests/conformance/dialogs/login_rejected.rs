//! [Formals B.7.5.2, B.7.6] a dialog initialisation the bank refuses: the
//! PIN is wrong. HIRMG carries 9050 ("Teilweise fehlerhaft") and 9800
//! ("Abgebrochen", Bezug Dialog [Codes B.4]); HIRMS refers 9942 ("PIN
//! ungültig", Bezug Element [Codes B.4]) to the PIN in HNSHA (segment 6,
//! element 4, group element 1).

use kontofux_fints::dialog::{Authenticated, Dialog};
use kontofux_fints::error::{DialogFate, Error};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::feedback::Scope;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{ElementRef, SystemId};

use super::{built, synchronised};
use crate::support::fixture::{SYSTEM_ID, SequenceEntropy, credentials, env, setup};
use crate::support::wire::assert_wire_eq;

/// Sends the initialisation of `login_tan` and returns the error of the
/// refusing answer.
fn refused(state: &mut AccessState) -> Error {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(&mut entropy)));
    assert_wire_eq(transmit.request(), vector!("dialogs/login_tan/01-init.request.fints"));
    let response = vector!("dialogs/login_rejected/01-init.response.fints");
    match transmit.receive(response, &credentials(), state, &mut env(&mut entropy)) {
        Err(error) => error,
        Ok(progress) => panic!("a refused initialisation must fail, got {progress:?}"),
    }
}

#[test]
fn a_refused_pin_is_a_credentials_error_with_every_return_code() {
    // [Formals B.7.5.2] class 9 for the message: the message is rejected;
    // "Grundsätzlich werden dem Kunden alle auftretenden Meldungen
    // mitgeteilt", in wire order, each with its scope. 9942 for the PIN in
    // HNSHA [Codes B.4] is the wrong PIN, reported as such (never retried).
    let error = refused(&mut synchronised(912));
    let Error::WrongPin(refused) = &error else { panic!("expected a wrong PIN, got {error:?}") };
    assert_eq!(refused.codes(), [ReturnCode::PIN_INVALID]);
    let feedback = refused.feedback();
    let codes: Vec<_> = feedback.iter().map(|feedback| (feedback.code().get(), feedback.scope())).collect();
    assert_eq!(codes, [(9050, Scope::Message), (9800, Scope::Message), (9942, Scope::Segment { number: 6 })]);
    let pin = feedback.iter().last().unwrap();
    assert_eq!(pin.element(), Some(ElementRef { element: 4, group_element: Some(1) }));
    assert_eq!(pin.text(), "PIN ungültig.");
}

#[test]
fn a_refused_initialisation_leaves_no_dialog() {
    // [Codes B.4] 9800: "Kreditinstitutsseitige Beendigung des Dialoges";
    // nothing is in doubt, no dialog end is sent.
    let error = refused(&mut synchronised(912));
    assert_eq!(error.dialog(), DialogFate::Closed);
}

#[test]
fn a_refused_initialisation_keeps_the_access_set_up() {
    // [Formals C.8] the system id stays valid; a wrong PIN does not undo the
    // synchronisation or the chosen method, and no UPD arrived.
    let mut state = synchronised(912);
    let _ = refused(&mut state);
    assert_eq!(state.system_id(), Some(&SystemId::new(SYSTEM_ID).unwrap()));
    assert_eq!(state.selected_tan_method().map(|method| method.id().get()), Some(912));
    assert!(state.user().is_none());
}
