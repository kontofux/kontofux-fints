//! The synthetic keys of `tests/vectors/rah`, a mock bank with RAH-10, and
//! key files made from them.

use std::sync::Arc;

use kontofux_fints::rah::{KeyHash, KeyOwner, VerifiedBankKeys};
use kontofux_fints::state::AccessState;
use kontofux_fints_keys::{
    KdfParams, KeyFile, Passphrase, PrivateKey, SoftwareCryptography, SoftwareKey, UnlockedKeyFile,
};
use kontofux_fints_testkit::bank::{At, Fault, MockBalance, MockBank, RahBank, Scenario};
use kontofux_fints_testkit::fixtures;

use super::{Flavour, KeyDriver};

macro_rules! key {
    ($name:literal) => {
        SoftwareKey::from_pkcs8_der(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/vectors/rah/",
            $name,
            ".p8.der"
        )))
        .unwrap()
    };
}

pub fn user_signing() -> SoftwareKey {
    key!("user-signing")
}

pub fn user_encryption() -> SoftwareKey {
    key!("user-encryption")
}

pub fn user_signing_2() -> SoftwareKey {
    key!("user-signing-2")
}

pub fn user_encryption_2() -> SoftwareKey {
    key!("user-encryption-2")
}

pub fn bank_signing() -> SoftwareKey {
    key!("bank-signing")
}

pub fn bank_encryption() -> SoftwareKey {
    key!("bank-encryption")
}

/// The hash value of `user-signing` for the INI letter, made by OpenSSL.
pub fn user_letter_hash() -> KeyHash {
    let text = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/rah/user-signing.ini-hash.hex"));
    KeyHash::parse(text).unwrap()
}

pub fn crypto() -> Arc<SoftwareCryptography> {
    Arc::new(SoftwareCryptography)
}

pub fn passphrase() -> Passphrase {
    Passphrase::new("correct horse battery staple".to_owned()).unwrap()
}

/// The cheapest derivation the limits allow: real Argon2id, fast tests.
pub fn params() -> KdfParams {
    KdfParams::new(KdfParams::MIN_MEMORY_KIB, KdfParams::MIN_ITERATIONS, 1).unwrap()
}

pub fn owner() -> KeyOwner {
    KeyOwner::new(fixtures::bank_code(), fixtures::user())
}

/// The bank's RAH-10 side with the synthetic bank keys; signing if `signs`.
pub fn rah_bank(signs: bool) -> RahBank {
    let bank = RahBank::new(crypto(), Arc::new(bank_encryption()));
    if signs { bank.signing(Arc::new(bank_signing())) } else { bank }
}

/// A bank whose RAH-10 side is `rah`, with a balance on the test account.
pub fn bank(rah: RahBank) -> MockBank {
    MockBank::new(scenario(rah))
}

fn scenario(rah: RahBank) -> Scenario {
    let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(123_456), fixtures::date(1, 2));
    Scenario::new().balance(balance).rah(rah)
}

/// A bank that signs and knows the user's keys `user-signing` and
/// `user-encryption` already (the first initialisation happened), and the
/// user's key file with them and the bank's keys.
pub fn ready() -> (MockBank, RahBank, UnlockedKeyFile) {
    let rah = rah_bank(true).user_keys(user_signing().public_key().clone(), user_encryption().public_key().clone());
    let file = key_file(&rah);
    (bank(rah.clone()), rah, file)
}

/// [`ready`], with `fault` at `at`.
pub fn ready_with(at: At, fault: Fault) -> (MockBank, UnlockedKeyFile) {
    let rah = rah_bank(true).user_keys(user_signing().public_key().clone(), user_encryption().public_key().clone());
    let file = key_file(&rah);
    (MockBank::new(scenario(rah).fault(at, fault)), file)
}

/// The user's key file with `user-signing`, `user-encryption` and the keys
/// of `rah`'s bank, verified.
pub fn key_file(rah: &RahBank) -> UnlockedKeyFile {
    let verified = VerifiedBankKeys::from_trusted_storage(rah.bank_keys());
    KeyFile::from_keys(owner(), verified, user_signing(), user_encryption(), &passphrase(), params()).unwrap()
}

/// An access of driver `F` to `bank`, synchronised with `file`'s keys.
pub fn synchronised<F: Flavour>(bank: &MockBank, file: &UnlockedKeyFile) -> F::Access {
    let mut access = F::build(bank.setup(), bank, AccessState::new());
    match access.synchronize(&file.credentials()) {
        Ok(kontofux_fints::sca::Step::Done(_)) => access,
        other => panic!("expected the synchronisation to be done, got {other:?}"),
    }
}
