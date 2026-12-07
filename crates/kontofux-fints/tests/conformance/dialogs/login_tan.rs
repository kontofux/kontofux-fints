//! [PINTAN B.4.3.3] dialog initialisation with strong customer
//! authentication, process variant 2: HKTAN process 4 with Segmentkennung
//! HKIDN, the challenge in HITAN, the TAN in HKTAN process 2; then the UPD
//! arrive and the signed dialog end follows [Formals C.4.2].

use kontofux_fints::dialog::{Authenticated, Dialog, Executed, Login};
use kontofux_fints::sca::{Challenge, TanChallenge};
use kontofux_fints::state::AccessState;

use super::{built, challenge, codes, done, exchange, synchronised};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup, tan};
use crate::support::segments::dialog;

/// Steps 1a and 1b: the initialisation and its challenge.
fn open(state: &mut AccessState, entropy: &mut SequenceEntropy) -> TanChallenge<Login> {
    let transmit = built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(entropy)));
    let challenge = challenge(exchange(
        transmit,
        vector!("dialogs/login_tan/01-init.request.fints"),
        vector!("dialogs/login_tan/01-init.response.fints"),
        state,
        entropy,
    ));
    match challenge {
        Challenge::Tan(tan) => tan,
        other => panic!("expected a TAN challenge, got {other:?}"),
    }
}

/// Steps 2a and 2b: the TAN and the completed initialisation.
pub(super) fn answer(state: &mut AccessState, entropy: &mut SequenceEntropy) -> Executed<Login> {
    let challenge = open(state, entropy);
    let resume = challenge.answer(tan());
    let transmit = built(Dialog::resume(resume, &setup(), &credentials(), &mut env(entropy)));
    done(exchange(
        transmit,
        vector!("dialogs/login_tan/02-tan.request.fints"),
        vector!("dialogs/login_tan/02-tan.response.fints"),
        state,
        entropy,
    ))
}

#[test]
fn the_initialisation_asks_for_a_tan() {
    // [PINTAN B.4.3.3] Schritt 1a: PIN:2 and function 912 in the signature
    // head [B.9.1, B.9.4], HKTAN #7 process 4 with HKIDN after HKVVB [B.4.3];
    // Schritt 1b: 0030 and HITAN with the challenge.
    let mut state = synchronised(912);
    let challenge = open(&mut state, &mut SequenceEntropy::new());
    assert_eq!(challenge.prompt().text(), "Bitte geben Sie die TAN ein.");
    assert_eq!(challenge.prompt().medium(), None);
}

#[test]
fn the_tan_completes_the_initialisation() {
    // [PINTAN B.4.3.3] Schritt 2a: HKTAN process 2 with the order reference
    // and "Weitere TAN folgt" N, PIN and TAN in the signature tail [B.9.7].
    let mut state = synchronised(912);
    let executed = answer(&mut state, &mut SequenceEntropy::new());
    assert_eq!(executed.dialog.id(), &dialog("DIALOG0001"));
    assert_eq!(executed.dialog.next_message_number(), 3);
    let reply = executed.outcome.expect("accepted");
    assert_eq!(codes(reply.feedback()), [10, 20, 3920]);
}

#[test]
fn the_user_parameter_data_arrive_with_the_last_answer() {
    // [PINTAN B.4.3.3] Schritt 2b (B): BPD, UPD and return codes; [Formals
    // C.3.2.3] "Die UPD werden sofort aktiv".
    let mut state = synchronised(912);
    let _ = answer(&mut state, &mut SequenceEntropy::new());
    let user = state.user().expect("UPD installed");
    assert_eq!(user.version(), 3);
    assert_eq!(user.accounts().len(), 1);
    assert_eq!(user.accounts()[0].holder(), "Erika Mustermann");
    assert_eq!(user.accounts()[0].reference().iban().map(|iban| iban.as_str()), Some("DE89370400440532013000"));
}

#[test]
fn the_signed_dialog_end_closes_the_dialog() {
    // [Formals C.4.2.1] the end message is signed like the initialisation;
    // [C.4.3] 0100.
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let executed = answer(&mut state, &mut entropy);
    let transmit = built(executed.dialog.end(&credentials(), &mut env(&mut entropy)));
    let reply = done(exchange(
        transmit,
        vector!("dialogs/login_tan/03-end.request.fints"),
        vector!("dialogs/login_tan/03-end.response.fints"),
        &mut state,
        &mut entropy,
    ));
    assert_eq!(codes(reply.feedback()), [100]);
}
