//! [Formals C.3.1.3] HKVVB carries the versions of the parameter data the
//! client holds, so that the bank sends newer ones only when needed
//! [C.3.2.2, C.3.2.3]; [Formals E.2 HIUPA "UPD-Version"] UPD answered with
//! version 0 are valid for that dialog only.

use kontofux_fints::dialog::{Authenticated, Dialog, Opened};
use kontofux_fints::state::AccessState;

use super::login_tan::answer;
use super::{built, done, exchange, synchronised};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};
use crate::support::wire::assert_wire_eq;

/// An access after the login of `login_tan`: BPD 12, UPD 3.
fn logged_in() -> AccessState {
    let mut state = synchronised(912);
    let _ = answer(&mut state, &mut SequenceEntropy::new());
    state
}

/// Opens the next dialog: its request must be `request`; the bank answers
/// with UPD version 0 [Formals E.2 HIUPA] and without strong
/// authentication.
fn reopen_with_upd_0(state: &mut AccessState, request: &[u8]) -> Opened<Authenticated> {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(&mut entropy)));
    done(exchange(transmit, request, vector!("dialogs/versions/02-upd0.response.fints"), state, &mut entropy))
}

/// The request of the next initialisation, without sending it.
fn next_initialisation(state: &AccessState) -> Vec<u8> {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(&mut entropy)));
    transmit.request().to_vec()
}

#[test]
fn the_next_initialisation_names_the_stored_versions() {
    // [Formals C.3.1.3] "Es ist die aktuelle Version der im Kundenprodukt
    // vorliegenden BPD einzustellen"; the same for the UPD: BPD 12, UPD 3.
    let state = logged_in();
    assert_eq!(state.user().map(|user| user.version()), Some(3));
    assert_wire_eq(&next_initialisation(&state), vector!("dialogs/versions/01-reinit.request.fints"));
}

#[test]
fn bank_parameter_data_the_bank_does_not_resend_are_kept() {
    // [Formals C.3.2.2] the bank sends BPD only when the client's version is
    // outdated: the login answer has none, so BPD 12 stay.
    let state = logged_in();
    assert_eq!(state.bank().map(|bank| bank.version()), Some(12));
}

#[test]
fn upd_version_0_is_not_kept_for_the_next_dialog() {
    // [Formals E.2 HIUPA] "die UPD sind dann nur für diesen Dialog gültig":
    // the next initialisation sends UPD version 0 (the request of
    // `login_tan`), not the 3 held before.
    let mut state = logged_in();
    let _ = reopen_with_upd_0(&mut state, vector!("dialogs/versions/01-reinit.request.fints"));
    assert_wire_eq(&next_initialisation(&state), vector!("dialogs/login_tan/01-init.request.fints"));
}
