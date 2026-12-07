//! Changing the user's keys (HBCI B.3.1.1.3, B.6.2.1): stage new keys,
//! write the key file, send the change signed with the old key, continue
//! with the new keys.

use kontofux_fints::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::rah::{KeyId, KeyRole, KeysChanged, MediumError, PrivateKey as _};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::Step;
use kontofux_fints::transport::Delivery;
use kontofux_fints_keys::{KeyFile, KeyFileError, UnlockedKeyFile};
use kontofux_fints_testkit::bank::{At, Fault, MockBank};

use crate::support::fixtures::{
    passphrase, ready, ready_with, synchronised, user_encryption, user_encryption_2, user_signing, user_signing_2,
};
use crate::support::{Flavour, KeyDriver};

both_drivers!(
    a_key_change_switches_to_the_new_keys,
    a_key_change_needs_staged_keys,
    a_key_change_whose_answer_was_lost_is_completed_with_the_new_keys,
    a_key_change_kept_only_before_a_crash_is_completed_with_the_new_keys,
    a_new_encryption_key_kept_only_before_a_crash_is_recognised_in_the_banks_answer,
    a_key_change_that_never_reached_the_bank_is_sent_again,
);

fn a_key_change_switches_to_the_new_keys<F: Flavour>() {
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    file.stage_key(KeyRole::Signing, user_signing_2()).unwrap();
    file.stage_key(KeyRole::Encryption, user_encryption_2()).unwrap();
    // Write before sending: once the bank accepted the change, only the new
    // private keys open its answers.
    file.to_bytes().unwrap();
    let credentials = file.credentials();

    let changed = access.change_keys(&credentials).unwrap().into_value();

    assert_eq!(changed.roles, [KeyRole::Signing, KeyRole::Encryption]);
    let second = KeyId::new(1, 2).unwrap();
    assert_eq!(file.medium().user_key(KeyRole::Signing).id(), second);
    assert_eq!(file.medium().user_key(KeyRole::Encryption).public_key(), user_encryption_2().public_key());
    let ledger = bank.rah().unwrap();
    assert_eq!(ledger.key_changes(), 1);
    assert_eq!(
        ledger.submitted_keys(),
        [user_signing_2().public_key().clone(), user_encryption_2().public_key().clone()]
    );
    // The bank verifies with the new key from now on, and the ids restart:
    // the signed end of the change's own dialog [Formals I.2.5] is the new
    // key's first signature [HBCI B.3.1.1.3], the next login its second.
    let before = ledger.signature_ids().len();
    assert_eq!(ledger.signature_ids().last().map(|id| id.get()), Some(1), "{:?}", ledger.signature_ids());
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the login with the new keys") };
    access.end(&credentials).unwrap();
    let ids = bank.rah().unwrap().signature_ids()[before..].iter().map(|id| id.get()).collect::<Vec<_>>();
    assert_eq!(ids.first(), Some(&2), "{ids:?}");
}

fn a_key_change_needs_staged_keys<F: Flavour>() {
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let refused = access.change_keys(&file.credentials()).unwrap_err();
    assert!(matches!(refused, Error::Security(SecurityError::Medium(MediumError::NothingStaged))), "{refused:?}");
}

#[test]
fn staged_keys_are_kept_in_the_key_file() {
    let (_, _, file) = ready();
    file.stage_key(KeyRole::Signing, user_signing_2()).unwrap();
    let restored = KeyFile::unlock(&file.to_bytes().unwrap(), &passphrase()).unwrap();
    let staged = restored.medium().staged_key(KeyRole::Signing).expect("staged");
    assert_eq!(staged.public_key(), user_signing_2().public_key());
    assert_eq!(staged.id(), KeyId::new(1, 2).unwrap());
}

#[test]
fn staged_keys_are_never_replaced_by_another_key_change() {
    // Once a change is staged it may already be at the bank [HBCI B.3.1.1.3:
    // the bank "verwendet ihn ab sofort"]: replacing its keys would lose the
    // only private keys the bank then accepts. Only an explicit discard
    // starts over.
    let (_, _, file) = ready();
    file.stage_key(KeyRole::Signing, user_signing_2()).unwrap();
    let staged = file.medium().staged_key(KeyRole::Signing).unwrap();

    let again = file.stage_key(KeyRole::Signing, user_signing_2());
    assert_eq!(again, Err(KeyFileError::Medium(MediumError::AlreadyStaged)));
    let begun = file.begin_key_change(&[KeyRole::Encryption]);
    assert_eq!(begun, Err(KeyFileError::Medium(MediumError::AlreadyStaged)));
    assert_eq!(file.medium().staged_key(KeyRole::Signing).unwrap().public_key(), staged.public_key());
    assert!(file.medium().staged_key(KeyRole::Encryption).is_none());

    file.medium().discard_staged().unwrap();
    file.stage_key(KeyRole::Signing, user_signing_2()).unwrap();
}

/// Stages both new keys on `file`.
fn stage_both(file: &UnlockedKeyFile) {
    file.stage_key(KeyRole::Signing, user_signing_2()).unwrap();
    file.stage_key(KeyRole::Encryption, user_encryption_2()).unwrap();
}

/// The change completed without sending it again: the new keys are
/// current, nothing is staged, the bank changed the keys once, and the new
/// keys open a dialog.
fn assert_completed<F: Flavour>(
    access: &mut F::Access,
    bank: &MockBank,
    credentials: &Credentials,
    changed: &KeysChanged,
    roles: &[KeyRole],
) {
    assert!(changed.already_in_effect, "{changed:?}");
    assert_eq!(changed.roles, roles);
    let medium = credentials.medium().expect("key credentials");
    assert!(KeyRole::ALL.iter().all(|role| medium.staged_key(*role).is_none()));
    assert_eq!(bank.rah().unwrap().key_changes(), 1, "the change was not sent again");
    // The bank refuses a signature id of the new key twice [HBCI B.4], so
    // the login also shows that the counter went on above every id used.
    let Ok(Step::Done(_)) = access.open(credentials) else { panic!("the login with the new keys") };
    access.end(credentials).unwrap();
}

fn a_key_change_whose_answer_was_lost_is_completed_with_the_new_keys<F: Flavour>() {
    // [HBCI B.6.2.1 Hinweis] "Falls der Kunde eine Schlüsseländerungsnachricht
    // sendet, diese aber … nicht beantwortet wird, sollte das Kundenprodukt
    // zunächst einen neuen Dialog auf Basis eines der Schlüsselpaare
    // aufbauen. Falls diese Nachricht abgelehnt wird ist ein erneuter
    // Versuch auf Basis eines anderen Schlüsselpaares vorzunehmen." The bank
    // took the change; its answer is lost.
    let (bank, file) = ready_with(At::KeyChange, Fault::ConnectionLost(Delivery::Unknown));
    let mut access = synchronised::<F>(&bank, &file);
    stage_both(&file);
    let credentials = file.credentials();
    let lost = access.change_keys(&credentials).unwrap_err();
    assert!(matches!(&lost, Error::Transport(error) if error.delivery() == Delivery::Unknown), "{lost:?}");
    assert!(file.medium().staged_key(KeyRole::Signing).is_some(), "nothing confirmed, nothing committed");

    let changed = access.change_keys(&credentials).unwrap().into_value();

    assert_eq!(file.medium().user_key(KeyRole::Signing).public_key(), user_signing_2().public_key());
    assert_eq!(file.medium().user_key(KeyRole::Encryption).public_key(), user_encryption_2().public_key());
    assert_completed::<F>(&mut access, &bank, &credentials, &changed, &[KeyRole::Signing, KeyRole::Encryption]);
}

fn a_key_change_kept_only_before_a_crash_is_completed_with_the_new_keys<F: Flavour>() {
    // The bank confirmed the change, but the process crashed before it wrote
    // the key file again: the copy written before sending holds the new keys
    // as staged and the old ones as current, which the bank refuses now.
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    stage_both(&file);
    let written = file.to_bytes().unwrap();
    access.change_keys(&file.credentials()).unwrap();
    drop(file);

    let restored = KeyFile::unlock(&written, &passphrase()).unwrap();
    assert_eq!(restored.medium().user_key(KeyRole::Signing).public_key(), user_signing().public_key());
    let credentials = restored.credentials();
    let mut access = F::build(bank.setup(), &bank, access.state().clone());
    let changed = access.change_keys(&credentials).unwrap().into_value();

    assert_eq!(restored.medium().user_key(KeyRole::Signing).public_key(), user_signing_2().public_key());
    assert_completed::<F>(&mut access, &bank, &credentials, &changed, &[KeyRole::Signing, KeyRole::Encryption]);
}

fn a_new_encryption_key_kept_only_before_a_crash_is_recognised_in_the_banks_answer<F: Flavour>() {
    // [HBCI B.3.1.1.3] after a change of the encryption key the bank
    // "verwendet ihn ab sofort … für alle Verschlüsselungen": the old
    // signing key still opens a dialog, and an answer encrypted for the new
    // key shows that the change took effect. Until then the staged key may
    // not be discarded: only it opens the bank's answers.
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    file.stage_key(KeyRole::Encryption, user_encryption_2()).unwrap();
    let written = file.to_bytes().unwrap();
    access.change_keys(&file.credentials()).unwrap();
    drop(file);

    let restored = KeyFile::unlock(&written, &passphrase()).unwrap();
    let credentials = restored.credentials();
    let mut access = F::build(bank.setup(), &bank, access.state().clone());
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the old signing key still signs") };
    access.end(&credentials).unwrap();
    assert_eq!(restored.medium().discard_staged(), Err(MediumError::StagedInUse));
    assert_eq!(restored.medium().user_key(KeyRole::Encryption).public_key(), user_encryption().public_key());

    let changed = access.change_keys(&credentials).unwrap().into_value();

    assert_eq!(restored.medium().user_key(KeyRole::Encryption).public_key(), user_encryption_2().public_key());
    assert_completed::<F>(&mut access, &bank, &credentials, &changed, &[KeyRole::Encryption]);
}

fn a_key_change_that_never_reached_the_bank_is_sent_again<F: Flavour>() {
    // [HBCI B.3.1.1.3] "Falls die Übermittlung der neuen Schlüssel aus
    // irgendeinem Grunde fehlschlägt, kann der Kunde den Vorgang beliebig
    // wiederholen."
    let (bank, file) = ready_with(At::KeyChange, Fault::ConnectionLost(Delivery::NotSent));
    let mut access = synchronised::<F>(&bank, &file);
    stage_both(&file);
    let credentials = file.credentials();
    access.change_keys(&credentials).unwrap_err();

    let changed = access.change_keys(&credentials).unwrap().into_value();

    assert!(!changed.already_in_effect, "confirmed by the bank's answer");
    assert_eq!(changed.roles, [KeyRole::Signing, KeyRole::Encryption]);
    assert_eq!(bank.rah().unwrap().key_changes(), 1);
}
