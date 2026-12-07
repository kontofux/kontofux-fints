//! [PINTAN B.4.3.3] Schritt 2b (A): the bank needs no strong authentication
//! (3076) and answers the initialisation at once, with HITAN process 4 and
//! the fillers "noref" and "nochallenge". [Formals C.3.2.2, C.3.2.3] the
//! answer carries newer BPD and UPD, which replace the stored ones.

use kontofux_fints::dialog::{Authenticated, Dialog, Opened};
use kontofux_fints::state::AccessState;

use super::{built, codes, done, exchange, synchronised};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};

fn open(state: &mut AccessState) -> Opened<Authenticated> {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(&mut entropy)));
    done(exchange(
        transmit,
        vector!("dialogs/login_exempt/01-init.request.fints"),
        vector!("dialogs/login_exempt/01-init.response.fints"),
        state,
        &mut entropy,
    ))
}

#[test]
fn an_exempt_initialisation_needs_no_tan() {
    // [PINTAN B.6.1] 3076 "Keine starke Authentifizierung erforderlich".
    let opened = open(&mut synchronised(912));
    assert_eq!(codes(opened.reply.feedback()), [10, 3050, 3050, 20, 3920, 3076]);
}

#[test]
fn newer_bank_parameter_data_replace_the_stored_ones() {
    // [Formals C.3.2.2] "so erhält der Kunde automatisch die aktuellen
    // Bankparameterdaten ... Die BPD werden sofort aktiv".
    let mut state = synchronised(912);
    assert_eq!(state.bank().unwrap().version(), 12);
    let revision = state.revision();
    let _ = open(&mut state);
    let bank = state.bank().unwrap();
    assert_eq!((bank.version(), bank.name()), (13, "Testbank Neu"));
    assert!(state.revision() > revision);
}

#[test]
fn user_parameter_data_are_installed() {
    // [Formals C.3.2.3] the UPD of the user who logs in.
    let mut state = synchronised(912);
    let _ = open(&mut state);
    let user = state.user().expect("UPD installed");
    assert_eq!(user.version(), 4);
    assert_eq!(user.accounts().len(), 1);
}

#[test]
fn the_tan_method_survives_new_parameter_data() {
    // [PINTAN B.8.2] the chosen method stays chosen while 3920 still allows it.
    let mut state = synchronised(912);
    let _ = open(&mut state);
    assert_eq!(state.selected_tan_method().map(|method| method.id().get()), Some(912));
}
