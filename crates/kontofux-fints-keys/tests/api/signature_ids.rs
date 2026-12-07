//! A key file restored from an older copy reuses signature ids; the bank
//! refuses them as double submissions (HBCI B.4, [Codes] 9390, 3390), and
//! a signature-id synchronisation repairs the counter (Formals C.8).

use kontofux_fints::Error;
use kontofux_fints::sca::Step;
use kontofux_fints_keys::KeyFile;

use crate::support::fixtures::{passphrase, ready, synchronised};
use crate::support::{Flavour, KeyDriver};

both_drivers!(
    an_older_key_file_is_repaired_by_a_signature_id_synchronisation,
    a_crash_before_the_key_file_is_written_reuses_no_signature_id,
);

fn an_older_key_file_is_repaired_by_a_signature_id_synchronisation<F: Flavour>() {
    let (bank, _, file) = ready();
    let old_copy = file.to_bytes().unwrap();
    let mut access = synchronised::<F>(&bank, &file);
    let used = bank.rah().unwrap().signature_ids().len() as u64;

    let restored = KeyFile::unlock(&old_copy, &passphrase()).unwrap();
    let credentials = restored.credentials();
    let refused = access.open(&credentials).unwrap_err();
    assert!(matches!(refused, Error::Rejected(_)), "a double submission: {refused:?}");

    let highest = access.synchronize_signature_id(&credentials).unwrap().into_value();
    assert_eq!(highest.map(|id| id.get()), Some(used));
    assert_eq!(restored.medium().next_signature_id().get(), used + 1);
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login after the repair") };
    access.end(&credentials).unwrap();
}

fn a_crash_before_the_key_file_is_written_reuses_no_signature_id<F: Flavour>() {
    // [HBCI B.4] the bank refuses a signature id it has seen ("dass innerhalb
    // eines bestimmten Zeitraums keine Sequenznummer mehrfach erscheint"),
    // but needs them neither in order nor without gaps (they "beim
    // Kreditinstitut nicht in derselben Reihenfolge eintreffen müssen"; it
    // keeps a list of the ids "eingereicht" or "noch nicht eingereicht").
    // The file therefore keeps a reserve above the counter: a dialog that
    // ran after the last write, before a crash, skips ids instead of
    // reusing them, and the next login is not refused as a double
    // submission.
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let written = file.to_bytes().unwrap();
    let credentials = file.credentials();
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login before the crash") };
    access.end(&credentials).unwrap();
    drop(file); // the crash: the file is not written again

    let restored = KeyFile::unlock(&written, &passphrase()).unwrap();
    let credentials = restored.credentials();
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login after the crash") };
    access.end(&credentials).unwrap();
    let ids: Vec<u64> = bank.rah().unwrap().signature_ids().iter().map(|id| id.get()).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "no id twice: {ids:?}");
}
