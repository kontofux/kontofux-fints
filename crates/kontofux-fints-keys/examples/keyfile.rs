//! A key file (RAH-10) from first-time setup to lock, with the blocking
//! driver (docs/GUIDE.md "Key files (RAH-10)"; HBCI B.3, B.6.2).
//!
//! Offline: the bank is the testkit's mock bank speaking RAH-10 with the
//! synthetic bank keys of `tests/vectors/rah`, never a real bank's. The key
//! file stays in memory here; an application writes its bytes atomically,
//! durably and privately, e.g. with `kontofux_fints_store_fs::write_private_atomic`
//! (crate documentation, "The key file on disk").

use std::error::Error;
use std::sync::Arc;

use kontofux_fints::blocking::Access;
use kontofux_fints::op::Balance;
use kontofux_fints::rah::{KeyOwner, KeyRole, LockReason, PrivateKey};
use kontofux_fints::sca::Step;
use kontofux_fints_keys::{KdfParams, KeyFile, Passphrase, SoftwareCryptography, SoftwareKey};
use kontofux_fints_testkit::bank::{MockBalance, MockBank, RahBank, Scenario};
use kontofux_fints_testkit::fixtures;

/// A synthetic key of the mock bank.
fn bank_key(der: &[u8]) -> Result<Arc<dyn PrivateKey>, Box<dyn Error>> {
    Ok(Arc::new(SoftwareKey::from_pkcs8_der(der)?))
}

/// The mock bank: it signs, and activates the user's keys without waiting
/// for the INI letter.
fn mock_bank() -> Result<(MockBank, RahBank), Box<dyn Error>> {
    let encryption = bank_key(include_bytes!("../tests/vectors/rah/bank-encryption.p8.der"))?;
    let signing = bank_key(include_bytes!("../tests/vectors/rah/bank-signing.p8.der"))?;
    let rah = RahBank::new(Arc::new(SoftwareCryptography), encryption).signing(signing).letter_required(false);
    let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(123_456), fixtures::date(1, 2));
    Ok((MockBank::new(Scenario::new().balance(balance).rah(rah.clone())), rah))
}

/// Application code: write the key file when its revision changed.
fn save(file: &kontofux_fints_keys::UnlockedKeyFile, saved: &mut (u64, Vec<u8>)) -> Result<(), Box<dyn Error>> {
    if file.revision() != saved.0 {
        *saved = (file.revision(), file.to_bytes()?);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let (bank, rah) = mock_bank()?;
    let crypto = SoftwareCryptography;
    let passphrase = Passphrase::new("correct horse battery staple".to_owned())?;
    let mut access = Access::builder(bank.setup(), bank.clone()).build();

    // The bank's keys, not trusted until the user compared the bank's INI letter.
    let fetched = access.fetch_bank_keys()?.into_value();
    println!("Compare with the bank's letter: {}", fetched.hash(&crypto)?);
    let letter = rah.letter_hash()?; // what the user reads from the letter
    let verified = fetched.verify(&letter, &crypto)?;

    // A new key file: two key pairs as long as the bank's key; write it before submitting.
    let owner = KeyOwner::new(fixtures::bank_code(), fixtures::user());
    let file = KeyFile::create(owner, verified, &passphrase, KdfParams::default())?;
    let mut saved = (file.revision(), file.to_bytes()?);
    let credentials = file.credentials();

    // Submit the public keys; print the INI letter if the bank asks for it.
    let submitted = access.submit_keys(&credentials)?.into_value();
    if submitted.letter_required == Some(true) {
        println!("{}", file.ini_letter(fixtures::now())?.to_text());
    }
    // Once the bank activated the keys: synchronise, as with PIN/TAN, but without a TAN.
    let Step::Done(_) = access.synchronize(&credentials)? else {
        return Err("RAH-10 needs no TAN".into());
    };
    save(&file, &mut saved)?;

    // Ordinary use: every message signed and encrypted, the signature counter on the medium.
    let Step::Done(_) = access.open(&credentials)? else {
        return Err("RAH-10 needs no TAN".into());
    };
    let balance = access.execute(&credentials, Balance::of(fixtures::account()))?;
    access.end(&credentials)?;
    if let Step::Done(reply) = balance {
        println!("Balance: {:?}", reply.value().booked().amount());
    }
    save(&file, &mut saved)?;

    // After a restart: the same file, unlocked with the passphrase.
    let file = KeyFile::unlock(&saved.1, &passphrase)?;
    let credentials = file.credentials();

    // A key change: new keys staged and written first, then sent.
    file.begin_key_change(&KeyRole::ALL)?;
    save(&file, &mut saved)?;
    let changed = access.change_keys(&credentials)?.into_value();
    println!("Changed: {:?}", changed.roles);
    save(&file, &mut saved)?;

    // A lock: afterwards the medium signs no more.
    access.lock_keys(&credentials, LockReason::SuspectedCompromise)?;
    save(&file, &mut saved)?;
    assert!(file.medium().is_locked());
    Ok(())
}
