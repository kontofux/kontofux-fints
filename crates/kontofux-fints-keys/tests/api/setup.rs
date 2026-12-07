//! First-time setup with a key file (HBCI B.3.1.1.2, Abbildung 4): fetch
//! the bank's keys, verify them with the bank's INI letter, make the key
//! file, submit the user's keys, print the user's INI letter, synchronise
//! the system id.

use kontofux_fints::rah::{KeyHash, KeyRole, KeyVerificationError, PrivateKey as _};
use kontofux_fints::sca::Step;
use kontofux_fints::state::AccessState;
use kontofux_fints_keys::KeyFile;
use kontofux_fints_testkit::fixtures;

use crate::support::fixtures::{
    bank, crypto, owner, params, passphrase, rah_bank, user_encryption, user_letter_hash, user_signing,
};
use crate::support::{Flavour, KeyDriver};

both_drivers!(
    the_banks_keys_are_fetched_and_verified_with_its_letter,
    a_wrong_letter_hash_refuses_the_keys,
    the_users_keys_are_submitted_and_the_bank_asks_for_the_letter,
    after_activation_the_system_id_is_synchronised,
);

fn the_banks_keys_are_fetched_and_verified_with_its_letter<F: Flavour>() {
    // [HBCI B.6.2.2] the first request, unsigned and unencrypted; [B.3.1.1.2
    // case A] the letter confirms the bank's signing key.
    let rah = rah_bank(true);
    let bank = bank(rah.clone());
    let mut access = F::build(bank.setup(), &bank, AccessState::new());

    let fetched = access.fetch_bank_keys().unwrap().into_value();

    let letter = rah.letter_hash().unwrap();
    assert_eq!(fetched.hash(crypto().as_ref()).unwrap(), letter, "what the application shows next to the letter");
    let verified = fetched.verify(&letter, crypto().as_ref()).unwrap();
    assert_eq!(verified.keys(), &rah.bank_keys());
    assert!(access.state().bank().is_some(), "the answer brings the bank parameter data [HBCI B.6.2.2]");
}

fn a_wrong_letter_hash_refuses_the_keys<F: Flavour>() {
    let bank = bank(rah_bank(true));
    let mut access = F::build(bank.setup(), &bank, AccessState::new());
    let fetched = access.fetch_bank_keys().unwrap().into_value();
    let misread = KeyHash::from_bytes([0x42; 32]);
    assert_eq!(fetched.verify(&misread, crypto().as_ref()), Err(KeyVerificationError::HashMismatch));
}

fn the_users_keys_are_submitted_and_the_bank_asks_for_the_letter<F: Flavour>() {
    // [HBCI B.6.2.3] signed and encrypted; [B.3.1.1.2 step 3 case A] 3310
    // "Ini-Brief erforderlich"; the letter shows the signing key and its
    // hash value [Abbildung 5].
    let rah = rah_bank(true);
    let bank = bank(rah.clone());
    let mut access = F::build(bank.setup(), &bank, AccessState::new());
    let fetched = access.fetch_bank_keys().unwrap().into_value();
    let verified = fetched.verify(&rah.letter_hash().unwrap(), crypto().as_ref()).unwrap();
    let file =
        KeyFile::from_keys(owner(), verified, user_signing(), user_encryption(), &passphrase(), params()).unwrap();

    let submitted = access.submit_keys(&file.credentials()).unwrap().into_value();

    assert_eq!(submitted.letter_required, Some(true));
    assert!(!submitted.activated);
    let ledger = bank.rah().unwrap();
    assert_eq!(ledger.submitted_keys(), [user_signing().public_key().clone(), user_encryption().public_key().clone()]);
    assert!(!ledger.keys_active(), "not before the letter arrived");
    let letter = file.ini_letter(fixtures::now()).unwrap();
    assert_eq!(letter.hash(), &user_letter_hash());
    assert_eq!(letter.public_key(), file.medium().user_key(KeyRole::Signing).public_key());
    let text = letter.to_text();
    for expected in ["Ini-Brief", "RAH-10", fixtures::USER, "3.0", &user_letter_hash().to_string()[..23]] {
        assert!(text.contains(expected), "{expected:?} missing in\n{text}");
    }
}

fn after_activation_the_system_id_is_synchronised<F: Flavour>() {
    // [HBCI B.3.1.1.2 step 4] "Bei RAH-10 hat eine Synchronisierung der
    // Kundensystem-ID zu erfolgen"; then orders may be sent (step 5).
    let rah = rah_bank(true).letter_required(false);
    let bank = bank(rah.clone());
    let mut access = F::build(bank.setup(), &bank, AccessState::new());
    let verified =
        access.fetch_bank_keys().unwrap().into_value().verify(&rah.letter_hash().unwrap(), crypto().as_ref()).unwrap();
    let file =
        KeyFile::from_keys(owner(), verified, user_signing(), user_encryption(), &passphrase(), params()).unwrap();
    let credentials = file.credentials();
    let submitted = access.submit_keys(&credentials).unwrap().into_value();
    assert!(submitted.activated);

    let synchronised = access.synchronize(&credentials).unwrap();

    assert!(matches!(synchronised, Step::Done(_)), "RAH-10 needs no TAN");
    assert!(access.state().system_id().is_some());
    assert!(bank.rah().unwrap().keys_active());
}

#[test]
fn a_new_key_file_has_keys_as_long_as_the_banks_signing_key() {
    // [HBCI B.3.1.1 "Schlüsselgenerierung bei RAH10"] "gleich der Länge des
    // öffentlichen Signierschlüssels des Instituts".
    let rah = rah_bank(true);
    let verified = kontofux_fints::rah::VerifiedBankKeys::from_trusted_storage(rah.bank_keys());
    let file = KeyFile::create(owner(), verified, &passphrase(), params()).unwrap();
    for role in KeyRole::ALL {
        assert_eq!(file.medium().user_key(role).public_key().bits(), 2048, "{role:?}");
    }
    assert_ne!(
        file.medium().user_key(KeyRole::Signing).public_key(),
        file.medium().user_key(KeyRole::Encryption).public_key(),
        "separate pairs [HBCI B.3.1 'dringend empfohlen']"
    );
}
