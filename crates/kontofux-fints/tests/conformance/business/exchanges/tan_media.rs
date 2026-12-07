//! [PINTAN B.4.3.1.3] the dialog that finds out the TAN media: a dialog
//! initialisation whose HKTAN process 4 names `HKTAB` as Segmentkennung,
//! with HKTAB [C.3.1.1 a)] in the same message; it must be possible without
//! strong authentication (3076) and is ended right after HITAB arrived.
//!
//! The world is the one of [`crate::dialogs`] (BPD 12, method 912). Method
//! 912 needs no medium name ("Bezeichnung des TAN-Mediums erforderlich" 0
//! in its HITANS), so HKTAN carries no filler for it.

use kontofux_fints::dialog::Dialog;

use crate::dialogs::{built, codes, done, exchange, synchronised};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};

#[test]
fn list_tan_media_lists_the_media_and_the_dialog_is_ended() {
    let mut state = synchronised(912);
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::list_tan_media(&setup(), &state, &credentials(), &mut env(&mut entropy)));
    let executed = done(exchange(
        transmit,
        vector!("business/tan-media/01-init.request.fints"),
        vector!("business/tan-media/01-init.response.fints"),
        &mut state,
        &mut entropy,
    ));
    let reply = executed.outcome.expect("accepted");
    assert_eq!(codes(reply.feedback()), [10, 3076, 20]);
    let names: Vec<_> = reply.value().iter().map(|medium| medium.name().as_str().to_owned()).collect();
    assert_eq!(names, ["TAN-Generator", "Mein Handy"]);
    assert!(reply.value().iter().all(|medium| medium.is_active()));

    // [PINTAN B.4.3.1.3] "Anschließend hat das Kundensystem den Dialog durch
    // Senden einer Dialogendenachricht (HKEND) zu beenden."
    let transmit = built(executed.dialog.end(&credentials(), &mut env(&mut entropy)));
    let ended = done(exchange(
        transmit,
        vector!("business/tan-media/02-end.request.fints"),
        vector!("business/tan-media/02-end.response.fints"),
        &mut state,
        &mut entropy,
    ));
    assert_eq!(codes(ended.feedback()), [100]);
}
