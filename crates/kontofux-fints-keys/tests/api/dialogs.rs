//! Ordinary dialogs with a key file: every message signed and encrypted
//! (HBCI B.5, Formals C.1.3), no TAN method needed, the signature counter
//! advancing and kept in the key file (HBCI B.4).

use kontofux_fints::op::Balance;
use kontofux_fints::sca::Step;
use kontofux_fints_keys::KeyFile;
use kontofux_fints_testkit::fixtures;

use crate::support::fixtures::{passphrase, ready, synchronised};
use crate::support::{Flavour, KeyDriver};

both_drivers!(
    a_dialog_is_signed_and_encrypted_with_the_key_file,
    the_signature_ids_count_up_from_one,
    the_key_file_keeps_the_counter_across_a_restart,
);

fn a_dialog_is_signed_and_encrypted_with_the_key_file<F: Flavour>() {
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let credentials = file.credentials();

    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login needs nothing else") };
    let balance = match access.execute(&credentials, Balance::of(fixtures::account())) {
        Ok(Step::Done(reply)) => reply.into_value(),
        other => panic!("expected the balance, got {other:?}"),
    };
    access.end(&credentials).unwrap();

    assert_eq!(balance.booked().amount(), fixtures::euros(123_456));
    assert!(access.state().selected_tan_method().is_none(), "RAH-10 has no TAN method");
    assert!(bank.ledger().messages().iter().any(|message| message.contains("HKSAL")));
}

fn the_signature_ids_count_up_from_one<F: Flavour>() {
    // [HBCI B.4] one counter per signing key; every signed message the next.
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let credentials = file.credentials();
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login needs nothing else") };
    access.end(&credentials).unwrap();

    let ids: Vec<u64> = bank.rah().unwrap().signature_ids().iter().map(|id| id.get()).collect();
    assert_eq!(ids, (1..=ids.len() as u64).collect::<Vec<_>>());
    assert!(ids.len() >= 4, "synchronisation, its end, login, end: {ids:?}");
    assert_eq!(file.medium().next_signature_id().get(), ids.len() as u64 + 1);
}

fn the_key_file_keeps_the_counter_across_a_restart<F: Flavour>() {
    // The application writes the file when its revision changed, like the
    // state (kontofux_fints::rah::SecurityMedium::revision).
    let (bank, _, file) = ready();
    let revision = file.revision();
    let access = synchronised::<F>(&bank, &file);
    assert_ne!(file.revision(), revision, "the dialog changed the medium");
    let saved = file.to_bytes().unwrap();
    let state = access.state().clone();
    drop(access);

    let restored = KeyFile::unlock(&saved, &passphrase()).unwrap();
    // The file keeps the counter with its reserve [HBCI B.4: gaps are
    // allowed, repeats are not]: the restored counter continues above every
    // id the medium signed.
    assert_eq!(restored.medium().next_signature_id(), file.medium().signature_id_to_store());
    assert!(restored.medium().next_signature_id() > file.medium().next_signature_id());
    let mut access = F::build(bank.setup(), &bank, state);
    let credentials = restored.credentials();
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login needs nothing else") };
    access.end(&credentials).unwrap();
}
