//! [Formals C.8] synchronisation (HKSYN mode 0) for a new system id;
//! [PINTAN B.8.2] with the one-step function 999, the answer lists the
//! user's TAN methods (3920); [PINTAN B.7] PIN/TAN needs a system id.

use kontofux_fints::dialog::{Authenticated, Dialog, Executed, Synchronize};
use kontofux_fints::error::{Error, SetupRequired};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::SystemId;

use super::{built, codes, done, exchange, run_anonymous, run_sync};
use crate::support::fixture::{SYSTEM_ID, SequenceEntropy, credentials, env, setup};

fn synchronise(state: &mut AccessState) -> Executed<Synchronize> {
    synchronise_answered(state, vector!("dialogs/sync/01-sync.response.fints"))
}

fn synchronise_answered(state: &mut AccessState, response: &[u8]) -> Executed<Synchronize> {
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::synchronize(&setup(), state, &credentials(), &mut env(&mut entropy)));
    done(exchange(transmit, vector!("dialogs/sync/01-sync.request.fints"), response, state, &mut entropy))
}

/// The vector's answer with `system_id` in `HISYN`, the sizes of the
/// message and of the encrypted data made to fit.
fn answer_assigning(system_id: &str) -> Vec<u8> {
    // ISO 8859-1: every byte is a character.
    let vector: String = vector!("dialogs/sync/01-sync.response.fints").iter().map(|&byte| char::from(byte)).collect();
    let size = |text: &str, from: &str, until: char| -> usize {
        let (_, rest) = text.split_once(from).expect("the size is there");
        rest.split_once(until).expect("the size ends").0.parse().expect("a size")
    };
    let (message, data) = (size(&vector, "HNHBK:1:3+", '+'), size(&vector, "HNVSD:999:1+@", '@'));
    let grown = |size: usize| size + system_id.chars().count() - SYSTEM_ID.len();
    vector
        .replace(&format!("HNHBK:1:3+{message:012}"), &format!("HNHBK:1:3+{:012}", grown(message)))
        .replace(&format!("HNVSD:999:1+@{data}@"), &format!("HNVSD:999:1+@{}@", grown(data)))
        .replace(&format!("+{SYSTEM_ID}'"), &format!("+{system_id}'"))
        .chars()
        .map(|character| u8::try_from(character).expect("ISO 8859-1"))
        .collect()
}

fn after_anonymous() -> AccessState {
    let mut state = AccessState::new();
    run_anonymous(&mut state);
    state
}

#[test]
fn the_synchronisation_replays() {
    // [Formals C.8.1.1] HNHBK, HNVSK, HNVSD(HNSHK, HKIDN, HKVVB, HKSYN,
    // HNSHA), HNHBS with system id 0 [C.8] and function 999 [PINTAN B.8.2];
    // HKVVB has the BPD version and the bank's default language
    // [Formals C.3.1.3]. Then the signed dialog end [C.4.2].
    let mut state = after_anonymous();
    run_sync(&mut state);
}

#[test]
fn the_bank_assigns_a_system_id() {
    // [Formals C.8.2.2] HISYN Kundensystem-ID for mode 0.
    let mut state = after_anonymous();
    let executed = synchronise(&mut state);
    assert_eq!(state.system_id(), Some(&SystemId::new(SYSTEM_ID).unwrap()));
    let summary = executed.outcome.expect("accepted").into_value();
    assert!(summary.new_system_id());
}

#[test]
fn a_system_id_outside_its_format_is_kept_as_sent_and_persists() {
    // [Formals B.4.2] "Kundensystem-ID" is an `id`, `an ..30`. A bank that
    // pads it, sends a control character or more characters is tolerated:
    // the id is the bank's own value, read byte for byte. What the state
    // then holds must load again after it was saved.
    for system_id in ["SYSID0001 ", " SYSID0001", "SYSID000\0", "SYSID000\u{7f}", "SYSID0001-0123456789-0123456789-X"] {
        let mut state = after_anonymous();
        let executed = synchronise_answered(&mut state, &answer_assigning(system_id));
        assert!(executed.outcome.is_ok(), "{system_id:?}");
        assert_eq!(state.system_id().map(SystemId::as_str), Some(system_id));
        let saved = state.to_bytes();
        let loaded = AccessState::from_bytes(&saved).unwrap_or_else(|error| panic!("{system_id:?} loads: {error}"));
        assert_eq!(loaded.system_id(), state.system_id());
        assert_eq!(loaded.to_bytes(), saved, "{system_id:?}");
    }
}

#[test]
fn the_allowed_tan_methods_are_learned() {
    // [PINTAN B.8.2] 3920 with P1..P10 from HITANS; [B.6.1] the client must
    // check them at every initialisation.
    let mut state = after_anonymous();
    let executed = synchronise(&mut state);
    let methods: Vec<_> =
        state.tan_methods().iter().map(|method| (method.id().get(), method.name().to_owned())).collect();
    assert_eq!(methods, [(912, "Smart-TAN optic".to_owned()), (913, "App-Freigabe".to_owned())]);
    assert!(state.tan_methods()[1].is_decoupled());
    assert!(!state.tan_methods()[0].medium_required());
    let summary = executed.outcome.expect("accepted").into_value();
    assert!(!summary.tan_method_selected(), "two methods: the user chooses");
}

#[test]
fn every_return_code_of_the_synchronisation_is_reported() {
    // [Formals B.7.2, B.7.3]
    let mut state = after_anonymous();
    let executed = synchronise(&mut state);
    assert_eq!(codes(executed.outcome.expect("accepted").feedback()), [10, 20, 3920, 20]);
}

#[test]
fn no_authenticated_dialog_before_the_synchronisation() {
    // [Formals C.8] "Bevor ein Benutzer ... Aufträge erteilen kann, hat er im
    // Wege einer Synchronisierung eine Kundensystem-ID ... anzufordern."
    let state = after_anonymous();
    let mut entropy = SequenceEntropy::new();
    let error = Dialog::<Authenticated>::open(&setup(), &state, &credentials(), &mut env(&mut entropy)).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::Synchronization)), "{error}");
}
