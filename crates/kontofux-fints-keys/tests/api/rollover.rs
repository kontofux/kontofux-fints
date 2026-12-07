//! The bank's routine key change (HBCI B.3.1.1.3): the bank announces its
//! new encryption key in the answer to a dialog initialisation, signed with
//! its trusted signing key; once it no longer holds the old key it answers
//! 9030 "Fehler bei Entschlüsselung", and the user fetches and verifies the
//! bank's keys again.

use std::sync::Arc;

use kontofux_fints::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::rah::{KeyId, PrivateKey as _};
use kontofux_fints::state::AccessState;
use kontofux_fints_testkit::bank::RahBank;

use crate::support::fixtures::{bank, crypto, key_file, rah_bank, user_encryption, user_encryption_2, user_signing};
use crate::support::{Flavour, KeyDriver};

both_drivers!(a_new_bank_key_announced_in_a_signed_answer_is_adopted, a_retired_bank_key_asks_for_the_new_keys);

/// The bank's encryption key after its change, named `1:2`. Any synthetic
/// key pair does; this one is reused from the user's second set.
fn new_bank_key() -> KeyId {
    KeyId::new(1, 2).unwrap()
}

/// A bank that signs, knows the user's keys, and changed its encryption key
/// since the user's key file was made; the file, made before the change.
fn rolled_over(retired: bool) -> (RahBank, kontofux_fints_keys::UnlockedKeyFile) {
    let before = rah_bank(true).user_keys(user_signing().public_key().clone(), user_encryption().public_key().clone());
    let file = key_file(&before);
    let after = before.new_encryption_key(Arc::new(user_encryption_2()), new_bank_key());
    (if retired { after.retire_previous_key() } else { after }, file)
}

fn a_new_bank_key_announced_in_a_signed_answer_is_adopted<F: Flavour>() {
    let (rah, file) = rolled_over(false);
    let bank = bank(rah);
    let mut access = F::build(bank.setup(), &bank, AccessState::new());
    let revision = file.revision();

    assert!(matches!(access.synchronize(&file.credentials()), Ok(kontofux_fints::sca::Step::Done(_))));

    let keys = file.medium().bank_keys().unwrap();
    assert_eq!(keys.encryption().id(), new_bank_key(), "adopted from the answer signed with the trusted key");
    assert_eq!(keys.encryption().key(), user_encryption_2().public_key());
    assert_ne!(file.revision(), revision, "the key file must be written again");
}

fn a_retired_bank_key_asks_for_the_new_keys<F: Flavour>() {
    let (rah, file) = rolled_over(true);
    let bank = bank(rah.clone());
    let mut access = F::build(bank.setup(), &bank, AccessState::new());
    let credentials = file.credentials();

    let refused = access.synchronize(&credentials).unwrap_err();
    assert!(matches!(refused, Error::Security(SecurityError::BankKeysOutdated)), "{refused:?}");
    assert!(access.state().system_id().is_none(), "nothing of the answer in clear text was applied");

    // [HBCI B.3.1.1.3] "Daraufhin sollte das Kundenprodukt … die neuen
    // Kreditinstitutsschlüssel anfordern", verified with the bank's letter.
    let fetched = access.fetch_bank_keys().unwrap().into_value();
    let verified = fetched.verify(&rah.letter_hash().unwrap(), crypto().as_ref()).unwrap();
    file.medium().trust_bank_keys(verified);
    assert!(access.synchronize(&credentials).is_ok());
}
