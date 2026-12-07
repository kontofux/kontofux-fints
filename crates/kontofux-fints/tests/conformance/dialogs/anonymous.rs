//! [Formals C.5] anonymous access: initialisation without signature, the
//! bank parameter data in the answer, dialog end. [PINTAN B.4.3.1] the
//! initialisation carries HKTAN #6 to signal the ability for strong
//! authentication.

use kontofux_fints::dialog::{Anonymous, Dialog, Opened};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{Protocol, SegmentId};

use super::{built, codes, done, exchange, run_anonymous};
use crate::support::fixture::{SequenceEntropy, env, setup};
use crate::support::segments::dialog;

fn open(state: &mut AccessState) -> Opened<Anonymous> {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Anonymous>::open(&setup(), state, &mut env(&mut entropy)));
    done(exchange(
        transmit,
        vector!("dialogs/anonymous/01-init.request.fints"),
        vector!("dialogs/anonymous/01-init.response.fints"),
        state,
        &mut entropy,
    ))
}

#[test]
fn the_anonymous_dialog_replays() {
    // [Formals C.5.1] HNHBK, HKIDN (9999999999, system id 0, status 0),
    // HKVVB (BPD 0, UPD 0, language 0), HNHBS; [C.5.3] HNHBK, HKEND, HNHBS.
    run_anonymous(&mut AccessState::new());
}

#[test]
fn the_bank_assigns_the_dialog_id() {
    // [Formals G "Dialog-ID"] 0 in the first message, the bank's id after.
    let opened = open(&mut AccessState::new());
    assert_eq!(opened.dialog.id(), &dialog("ANON0001"));
    assert_eq!(opened.dialog.next_message_number(), 2);
}

#[test]
fn the_answer_installs_the_bank_parameter_data() {
    // [Formals C.3.2.2] "Die BPD werden sofort aktiv"; [D.2] HIBPA,
    // [D.6] the parameter segments offer their transactions.
    let mut state = AccessState::new();
    let before = state.revision();
    let _ = open(&mut state);
    let bank = state.bank().expect("BPD installed");
    assert_eq!(bank.version(), 12);
    assert_eq!(bank.name(), "Testbank");
    assert_eq!(bank.protocols(), [Protocol::FinTs300]);
    let catalog = bank.catalog();
    assert_eq!(catalog.versions(SegmentId::from_static("HKTAN")).collect::<Vec<_>>(), [6, 7]);
    assert_eq!(catalog.versions(SegmentId::from_static("HKTAB")).collect::<Vec<_>>(), [5]);
    assert!(state.revision() > before);
}

#[test]
fn an_anonymous_dialog_learns_no_user_data() {
    // [Formals C.5.1] no UPD were sent; [C.8] no system id without
    // synchronisation.
    let mut state = AccessState::new();
    let _ = open(&mut state);
    assert!(state.user().is_none());
    assert!(state.system_id().is_none());
    // No 3920 either: the methods the BPD describe are offered, none
    // confirmed for the user.
    assert!(state.tan_methods().iter().all(|method| !method.is_confirmed()));
}

#[test]
fn every_return_code_of_the_initialisation_is_reported() {
    // [Formals B.7.2, B.7.3] HIRMG and both HIRMS, in wire order.
    let opened = open(&mut AccessState::new());
    assert_eq!(codes(opened.reply.feedback()), [10, 3050, 20, 3076]);
}

#[test]
fn the_dialog_end_is_confirmed() {
    // [Formals C.5.3] 0100 Dialog beendet.
    let mut state = AccessState::new();
    let opened = open(&mut state);
    let mut entropy = SequenceEntropy::new();
    let transmit = built(opened.dialog.end(&mut env(&mut entropy)));
    let reply = done(exchange(
        transmit,
        vector!("dialogs/anonymous/02-end.request.fints"),
        vector!("dialogs/anonymous/02-end.response.fints"),
        &mut state,
        &mut entropy,
    ));
    assert_eq!(codes(reply.feedback()), [100]);
}
