//! The key file: the user's RAH-10 medium at rest, encrypted with a key
//! derived from a passphrase (format in the crate documentation).

mod content;
mod envelope;
mod params;
mod reader;

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kontofux_fints::rah::{
    BankKeys, IniLetter, KeyId, KeyOwner, KeyRole, MediumError, PrivateKey as _, SecurityMedium, UserKey,
    VerifiedBankKeys,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::types::Timestamp;

pub use self::params::{KdfParams, KeyFileError, Passphrase};

use self::content::{Content, StoredKey};
use self::envelope::Protection;
use crate::crypto::SoftwareCryptography;
use crate::key::SoftwareKey;

/// How often [`UnlockedKeyFile::to_bytes`] reads a medium that changes
/// under it before it gives up with [`KeyFileError::Busy`].
const SNAPSHOT_ATTEMPTS: usize = 8;

/// Making and opening key files. A namespace: the file itself is bytes the
/// application keeps (crate documentation, "The key file on disk").
#[derive(Debug)]
pub enum KeyFile {}

impl KeyFile {
    /// The largest key file: [`KeyFile::unlock`] refuses a longer one
    /// ([`KeyFileError::TooLarge`]), so an application reads at most this
    /// many bytes from disk.
    pub const MAX_LEN: u64 = envelope::MAX_FILE_LEN as u64;

    /// A new medium for `owner`: generates the signing and the encryption
    /// key pair, as long as the bank's signing key, or its encryption key if
    /// it does not sign (HBCI B.3.1.1 "Schlüsselgenerierung bei RAH10"),
    /// named [`KeyId::FIRST`], and puts the verified bank keys on it. Write
    /// it with [`UnlockedKeyFile::to_bytes`] before submitting the keys.
    ///
    /// The key pairs, the salt and the nonces of the file come from the
    /// operating system (crate documentation, "Randomness").
    pub fn create(
        owner: KeyOwner,
        bank: VerifiedBankKeys,
        passphrase: &Passphrase,
        params: KdfParams,
    ) -> Result<UnlockedKeyFile, KeyFileError> {
        let bits = bank_key_bits(bank.keys());
        let signing = SoftwareKey::generate(bits)?;
        let encryption = SoftwareKey::generate(bits)?;
        let protection = Protection::new(passphrase, params)?;
        Ok(UnlockedKeyFile::new(owner, bank, signing, encryption, protection))
    }

    /// A new medium for `owner` with existing key pairs: to import keys, and
    /// for tests with synthetic keys. The keys are named [`KeyId::FIRST`].
    /// One key pair for both roles is refused ([`KeyFileError::SameKeyPair`],
    /// HBCI B.3.1).
    pub fn from_keys(
        owner: KeyOwner,
        bank: VerifiedBankKeys,
        signing: SoftwareKey,
        encryption: SoftwareKey,
        passphrase: &Passphrase,
        params: KdfParams,
    ) -> Result<UnlockedKeyFile, KeyFileError> {
        if signing.public_key() == encryption.public_key() {
            return Err(KeyFileError::SameKeyPair);
        }
        let protection = Protection::new(passphrase, params)?;
        Ok(UnlockedKeyFile::new(owner, bank, signing, encryption, protection))
    }

    /// Opens a key file with its passphrase. Untrusted input: every length
    /// and parameter is checked before it is used.
    pub fn unlock(bytes: &[u8], passphrase: &Passphrase) -> Result<UnlockedKeyFile, KeyFileError> {
        let (protection, plaintext) = envelope::open(bytes, passphrase)?;
        let content = Content::decode(&plaintext)?;
        UnlockedKeyFile::restore(content, protection)
    }
}

/// An opened key file: the medium in memory, and what is needed to write it
/// back without asking for the passphrase again (the derived key, erased
/// when dropped). `Debug` prints the medium's names only.
pub struct UnlockedKeyFile {
    medium: Arc<SecurityMedium>,
    /// The private keys this file put on the medium. The medium holds them
    /// as `dyn PrivateKey`, which cannot be written; the file keeps its own
    /// handles to find them by their public half. Pruned to the keys still
    /// on the medium whenever the file is written. Locked before the medium
    /// wherever both are used, so that writing never loses a key staged
    /// at the same time.
    keys: Mutex<Vec<Arc<SoftwareKey>>>,
    protection: Protection,
}

impl UnlockedKeyFile {
    fn new(
        owner: KeyOwner,
        bank: VerifiedBankKeys,
        signing: SoftwareKey,
        encryption: SoftwareKey,
        protection: Protection,
    ) -> Self {
        let (signing, encryption) = (Arc::new(signing), Arc::new(encryption));
        let medium = SecurityMedium::new(
            owner,
            Arc::new(SoftwareCryptography),
            UserKey::new(KeyId::FIRST, Arc::clone(&signing) as _),
            UserKey::new(KeyId::FIRST, Arc::clone(&encryption) as _),
        )
        .with_bank_keys(bank);
        Self { medium: Arc::new(medium), keys: Mutex::new(vec![signing, encryption]), protection }
    }

    fn restore(content: Content, protection: Protection) -> Result<Self, KeyFileError> {
        let (medium, keys) = Self::restore_medium(content)?;
        Ok(Self { medium: Arc::new(medium), keys: Mutex::new(keys), protection })
    }

    /// The medium a decoded file describes, and the private keys on it.
    fn restore_medium(content: Content) -> Result<(SecurityMedium, Vec<Arc<SoftwareKey>>), KeyFileError> {
        let find = |role: KeyRole, staged: bool| {
            content.user_keys.iter().find(|stored| stored.role == role && stored.staged == staged)
        };
        let current = |role| find(role, false).map(user_key).ok_or(KeyFileError::Corrupt);
        let (signing, encryption) = (current(KeyRole::Signing)?, current(KeyRole::Encryption)?);
        let mut medium =
            SecurityMedium::new(content.owner.clone(), Arc::new(SoftwareCryptography), signing, encryption)
                .with_next_signature_id(content.next_signature_id);
        if let Some(bank) = content.bank.clone() {
            medium = medium.with_bank_keys(VerifiedBankKeys::from_trusted_storage(bank));
        }
        for role in KeyRole::ALL {
            if let Some(staged) = find(role, true) {
                if staged.id.version() <= medium.user_key(role).id().version() {
                    return Err(KeyFileError::Corrupt);
                }
                medium = medium.with_staged(role, user_key(staged));
            }
        }
        if content.locked {
            medium = medium.with_locked();
        }
        let keys = content.user_keys.into_iter().map(|stored| stored.key).collect();
        Ok((medium, keys))
    }

    /// The medium.
    pub fn medium(&self) -> &Arc<SecurityMedium> {
        &self.medium
    }

    /// Credentials for the calls of an access: they share the medium, so
    /// what the calls change (signature ids, keys) is in this file's next
    /// [`UnlockedKeyFile::to_bytes`].
    pub fn credentials(&self) -> Credentials {
        Credentials::key(Arc::clone(&self.medium))
    }

    /// Changes whenever the file must be written again (see
    /// [`SecurityMedium::revision`]).
    pub fn revision(&self) -> u64 {
        self.medium.revision()
    }

    /// The file as it is now, encrypted with a fresh nonce from the
    /// operating system (crate documentation, "Randomness").
    ///
    /// Write it between the calls of an access: a medium that keeps changing
    /// while it is read gives [`KeyFileError::Busy`] rather than a file that
    /// mixes two states.
    pub fn to_bytes(&self) -> Result<Vec<u8>, KeyFileError> {
        let mut keys = self.keys();
        let content = self.snapshot(&keys)?;
        keys.retain(|key| content.user_keys.iter().any(|stored| Arc::ptr_eq(&stored.key, key)));
        drop(keys);
        self.protection.seal(content.encode()?)
    }

    /// Protects the file with another passphrase (a new salt from the
    /// operating system) from the next [`UnlockedKeyFile::to_bytes`] on.
    pub fn change_passphrase(&mut self, passphrase: &Passphrase, params: KdfParams) -> Result<(), KeyFileError> {
        self.protection = Protection::new(passphrase, params)?;
        Ok(())
    }

    /// Generates new key pairs for `roles`, with the current version + 1,
    /// and stages them for a key change (HBCI B.3.1.1.3, B.6.2.1). **Write
    /// the file before** sending the change.
    ///
    /// The new keys are as long as the bank's signing key, or its encryption
    /// key if it does not sign (HBCI B.3.1.1 "Schlüsselgenerierung bei
    /// RAH10"); without bank keys as long as the current ones. Nothing is
    /// staged unless every key could be made.
    ///
    /// Refused with [`MediumError::AlreadyStaged`] while any key is staged:
    /// a change that may have reached the bank is completed with
    /// `change_keys` (or, if it was never sent, dropped with
    /// [`SecurityMedium::discard_staged`]) before another one begins.
    ///
    /// The key pairs come from the operating system's randomness.
    pub fn begin_key_change(&self, roles: &[KeyRole]) -> Result<(), KeyFileError> {
        if KeyRole::ALL.iter().any(|role| self.medium.staged_key(*role).is_some()) {
            return Err(KeyFileError::Medium(MediumError::AlreadyStaged));
        }
        let bank = self.medium.bank_keys();
        let mut generated = Vec::new();
        for role in roles.iter().copied().collect::<BTreeSet<_>>() {
            let current = self.medium.user_key(role);
            next_id(current.id())?;
            let bits = bank.as_ref().map_or_else(|| whole_bytes(current.public_key().bits()), bank_key_bits);
            generated.push((role, SoftwareKey::generate(bits)?));
        }
        generated.into_iter().try_for_each(|(role, key)| self.stage_key(role, key))
    }

    /// Stages `key` as the new key pair of `role` (current version + 1): to
    /// import a key, and for tests with synthetic keys. A key staged for
    /// `role` already is never replaced ([`MediumError::AlreadyStaged`]).
    pub fn stage_key(&self, role: KeyRole, key: SoftwareKey) -> Result<(), KeyFileError> {
        let mut keys = self.keys();
        let id = next_id(self.medium.user_key(role).id())?;
        let key = Arc::new(key);
        self.medium.stage_key(role, UserKey::new(id, Arc::clone(&key) as _))?;
        keys.push(key);
        Ok(())
    }

    /// The INI letter for the current signing key (HBCI B.3.1.1.2).
    pub fn ini_letter(&self, created: Timestamp) -> Result<IniLetter, KeyFileError> {
        Ok(IniLetter::new(&self.medium, created)?)
    }

    /// The medium as the file holds it, read while it did not change.
    fn snapshot(&self, keys: &[Arc<SoftwareKey>]) -> Result<Content, KeyFileError> {
        for _ in 0..SNAPSHOT_ATTEMPTS {
            let revision = self.medium.revision();
            let content = self.read_medium(keys)?;
            if self.medium.revision() == revision {
                return Ok(content);
            }
        }
        Err(KeyFileError::Busy)
    }

    fn read_medium(&self, keys: &[Arc<SoftwareKey>]) -> Result<Content, KeyFileError> {
        let mut user_keys = Vec::new();
        for role in KeyRole::ALL {
            user_keys.push(stored(keys, role, false, &self.medium.user_key(role))?);
            if let Some(staged) = self.medium.staged_key(role) {
                user_keys.push(stored(keys, role, true, &staged)?);
            }
        }
        Ok(Content {
            owner: self.medium.owner().clone(),
            user_keys,
            bank: self.medium.bank_keys(),
            next_signature_id: self.medium.signature_id_to_store(),
            locked: self.medium.is_locked(),
        })
    }

    fn keys(&self) -> MutexGuard<'_, Vec<Arc<SoftwareKey>>> {
        // Nothing panics while holding the lock; a poisoned lock still holds
        // a consistent list.
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for UnlockedKeyFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnlockedKeyFile").field("medium", &self.medium).finish_non_exhaustive()
    }
}

/// The size of new user keys (HBCI B.3.1.1 "Schlüsselgenerierung bei
/// RAH10": "gleich der Länge des öffentlichen Signierschlüssels des
/// Instituts"): that of the bank's signing key, or of its encryption key if
/// it does not sign.
fn bank_key_bits(bank: &BankKeys) -> usize {
    whole_bytes(bank.letter_key().key().bits())
}

/// `bits` rounded up to whole bytes: [`SoftwareKey::generate`] makes keys
/// of whole bytes, and a key of 2048 to 4096 bits stays within them.
fn whole_bytes(bits: usize) -> usize {
    bits.next_multiple_of(8)
}

/// The medium's key named by a stored key pair.
fn user_key(stored: &StoredKey) -> UserKey {
    UserKey::new(stored.id, Arc::clone(&stored.key) as _)
}

/// The stored form of the medium's key `key`: the private key this file
/// holds for its public half. A key this file did not make cannot be
/// written ([`KeyFileError::Corrupt`]).
fn stored(keys: &[Arc<SoftwareKey>], role: KeyRole, staged: bool, key: &UserKey) -> Result<StoredKey, KeyFileError> {
    let private =
        keys.iter().find(|candidate| candidate.public_key() == key.public_key()).ok_or(KeyFileError::Corrupt)?;
    Ok(StoredKey { role, staged, id: key.id(), key: Arc::clone(private) })
}

/// The name of the key that follows `current` in a key change: the same
/// number, the next version (HBCI B.6.2.1).
fn next_id(current: KeyId) -> Result<KeyId, KeyFileError> {
    KeyId::new(current.number(), current.version().saturating_add(1))
        .map_err(|_| KeyFileError::Medium(MediumError::NotANewerKey))
}

/// The entry points of the fuzz targets (crate root, `fuzzing`).
pub(crate) mod fuzzing {
    use zeroize::Zeroizing;

    use super::{Content, KeyFileError, Passphrase, UnlockedKeyFile, envelope};

    /// The plaintext of the key file `bytes` if it opens with `passphrase`:
    /// the known-good value the content target varies.
    pub fn plaintext(bytes: &[u8], passphrase: &Passphrase) -> Option<Zeroizing<Vec<u8>>> {
        envelope::open(bytes, passphrase).ok().map(|(_, plaintext)| plaintext)
    }

    /// What [`super::KeyFile::unlock`] does with the plaintext once it is
    /// decrypted: decodes it and restores the medium.
    pub fn decode_content(plaintext: &[u8]) -> Result<(), KeyFileError> {
        UnlockedKeyFile::restore_medium(Content::decode(plaintext)?).map(|_| ())
    }
}
