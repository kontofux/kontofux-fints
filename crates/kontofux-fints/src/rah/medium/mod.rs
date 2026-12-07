//! The security medium (Sicherheitsmedium, HBCI B.2.3): what the user's
//! side of RAH-10 holds between messages.

mod change;
mod counter;

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::crypto::{Cryptography, PrivateKey};
use super::exchange::VerifiedBankKeys;
use super::keys::{BankKey, BankKeys, KeyId, KeyOwner, KeyRole, PublicKey, SignatureId};
use crate::security::{SecurityMethod, SecurityProfile};

/// One of the user's key pairs: its name and the private key, which stays
/// inside its implementation ([`PrivateKey`]).
#[derive(Clone)]
pub struct UserKey {
    id: KeyId,
    key: Arc<dyn PrivateKey>,
}

impl UserKey {
    /// The key pair `key`, named `id`.
    pub fn new(id: KeyId, key: Arc<dyn PrivateKey>) -> Self {
        Self { id, key }
    }

    /// Number and version.
    pub fn id(&self) -> KeyId {
        self.id
    }

    /// The public half, as HKSAK sends it and the INI letter shows it.
    pub fn public_key(&self) -> &PublicKey {
        self.key.public_key()
    }

    /// The private key, for the mechanism.
    pub(crate) fn private(&self) -> &dyn PrivateKey {
        self.key.as_ref()
    }
}

impl fmt::Debug for UserKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UserKey").field("id", &self.id).field("key", self.key.public_key()).finish()
    }
}

/// Why the medium refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediumError {
    /// The signature ids of the key are used up (`num ..16`).
    SignatureIdsExhausted,
    /// A new key must have a higher version than the current one (HBCI
    /// B.6.2.1) and the role of the slot it is staged for.
    NotANewerKey,
    /// No key change is staged.
    NothingStaged,
    /// A key of this role is staged already: it may be at the bank
    /// (HBCI B.3.1.1.3), so it is never replaced. Complete the change
    /// (`change_keys`), or drop it with `SecurityMedium::discard_staged`
    /// if it was never sent.
    AlreadyStaged,
    /// The bank answered for the staged encryption key: it took the key
    /// change (HBCI B.3.1.1.3), and only the staged key opens its answers.
    /// Complete the change (`change_keys`) instead of discarding it.
    StagedInUse,
}

impl fmt::Display for MediumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SignatureIdsExhausted => "the signature ids of the key are used up",
            Self::NotANewerKey => "the new key is not newer than the current one",
            Self::NothingStaged => "no key change is staged",
            Self::AlreadyStaged => "a new key is staged already",
            Self::StagedInUse => "the bank already uses the staged key",
        })
    }
}

impl std::error::Error for MediumError {}

/// The user's RAH-10 security medium in memory: the user's two key pairs,
/// the bank's public keys the user verified, the signature counter, and a
/// key change in progress. It is what [`Credentials::key`] carries
/// (docs/ARCHITECTURE.md §6.1).
///
/// The core holds no file and no passphrase: an application loads the
/// medium from wherever it keeps it (`kontofux-fints-keys` reads its
/// passphrase-protected key file into one) and writes it back when
/// [`SecurityMedium::revision`] changed, as it does with the access state.
/// What changes it:
///
/// - every signed message takes the next signature id (HBCI B.4
///   "Doppeleinreichungskontrolle"), so the revision changes in every
///   dialog. The copy to write keeps a reserve above the counter
///   ([`SecurityMedium::signature_id_to_store`]), so that a crash before the
///   next write skips ids instead of reusing them; a medium restored from a
///   copy older than that reuses signature ids, which the bank refuses as a
///   double submission, and a signature-id synchronisation (Formals C.8)
///   repairs that;
/// - a verified answer that reports the bank's highest signature id
///   (`HISYN` of a signature-id synchronisation) raises the counter above it;
/// - a key change: new keys are *staged* first, and must be saved before
///   they are sent; a staged key is never replaced. The bank's confirmation
///   makes them current and restarts the signature ids at 1 (HBCI
///   B.3.1.1.3, B.6.2.1); a change the bank took although its answer was
///   lost or not saved is recognised by `change_keys` (B.6.2.1 Hinweis);
/// - new bank keys the user verified, or that an answer signed with the
///   bank's trusted signing key announced (HBCI B.3.1.1.3);
/// - a confirmed lock (HBCI B.6.2.4): the medium no longer signs.
///
/// Shared by the calls of an access behind an [`Arc`]; the methods take
/// `&self` and lock internally. `Debug` prints names and sizes only.
///
/// [`Credentials::key`]: crate::sca::Credentials::key
pub struct SecurityMedium {
    owner: KeyOwner,
    crypto: Arc<dyn Cryptography>,
    inner: Mutex<Inner>,
}

/// What changes while the medium is in use.
#[derive(Debug)]
struct Inner {
    signing: UserKey,
    encryption: UserKey,
    staged_signing: Option<UserKey>,
    staged_encryption: Option<UserKey>,
    bank: Option<BankKeys>,
    next_signature_id: SignatureId,
    /// Above every id signed so far and at least half the reserve above
    /// the counter (after the first signature): where a copy written now
    /// lets the counter continue.
    reserved_signature_id: SignatureId,
    /// An authentic bank answer was encrypted for the staged encryption key:
    /// the bank took the key change (HBCI B.3.1.1.3). Not kept: the next
    /// answer shows it again.
    staged_in_use: bool,
    locked: bool,
    revision: u64,
}

impl Inner {
    /// Records a change that must be kept ([`SecurityMedium::revision`]).
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

impl SecurityMedium {
    /// A medium with the user's current key pairs, without bank keys, whose
    /// next signature id is [`SignatureId::FIRST`].
    pub fn new(owner: KeyOwner, crypto: Arc<dyn Cryptography>, signing: UserKey, encryption: UserKey) -> Self {
        let inner = Inner {
            signing,
            encryption,
            staged_signing: None,
            staged_encryption: None,
            bank: None,
            next_signature_id: SignatureId::FIRST,
            reserved_signature_id: SignatureId::FIRST,
            staged_in_use: false,
            locked: false,
            revision: 0,
        };
        Self { owner, crypto, inner: Mutex::new(inner) }
    }

    /// Restores the bank keys the user verified before.
    #[must_use]
    pub fn with_bank_keys(self, keys: VerifiedBankKeys) -> Self {
        self.lock().bank = Some(keys.into_keys());
        self
    }

    /// Restores the next signature id: the one that
    /// [`SecurityMedium::signature_id_to_store`] gave when the medium was
    /// written.
    #[must_use]
    pub fn with_next_signature_id(self, next: SignatureId) -> Self {
        let mut inner = self.lock();
        inner.next_signature_id = next;
        inner.reserved_signature_id = next;
        drop(inner);
        self
    }

    /// Restores a staged key change.
    #[must_use]
    pub fn with_staged(self, role: KeyRole, key: UserKey) -> Self {
        let mut inner = self.lock();
        match role {
            KeyRole::Signing => inner.staged_signing = Some(key),
            KeyRole::Encryption => inner.staged_encryption = Some(key),
        }
        drop(inner);
        self
    }

    /// Restores a confirmed lock.
    #[must_use]
    pub fn with_locked(self) -> Self {
        self.lock().locked = true;
        self
    }

    /// Whose keys these are.
    pub fn owner(&self) -> &KeyOwner {
        &self.owner
    }

    /// `RAH:10`, the one profile for software keys (HBCI B.1.5).
    pub fn profile(&self) -> SecurityProfile {
        SecurityProfile { method: SecurityMethod::Rah, version: 10 }
    }

    /// The cryptography of the medium's keys.
    pub fn cryptography(&self) -> &dyn Cryptography {
        self.crypto.as_ref()
    }

    /// The user's current key pair of `role`.
    pub fn user_key(&self, role: KeyRole) -> UserKey {
        let inner = self.lock();
        match role {
            KeyRole::Signing => inner.signing.clone(),
            KeyRole::Encryption => inner.encryption.clone(),
        }
    }

    /// The new key pair of `role` that a key change will send, if one is
    /// staged.
    pub fn staged_key(&self, role: KeyRole) -> Option<UserKey> {
        let inner = self.lock();
        match role {
            KeyRole::Signing => inner.staged_signing.clone(),
            KeyRole::Encryption => inner.staged_encryption.clone(),
        }
    }

    /// The bank's public keys, once the user verified them.
    pub fn bank_keys(&self) -> Option<BankKeys> {
        self.lock().bank.clone()
    }

    /// The signature id the next signed message will carry.
    pub fn next_signature_id(&self) -> SignatureId {
        self.lock().next_signature_id
    }

    /// Whether the bank confirmed a lock of the keys: the medium no longer
    /// signs, and only a new first initialisation unlocks the user (HBCI
    /// B.3.2 "Entsperrung").
    pub fn is_locked(&self) -> bool {
        self.lock().locked
    }

    /// A counter that changes whenever something changes that must be kept:
    /// write the medium back when it differs from the value at loading.
    /// Like [`AccessState::revision`](crate::state::AccessState::revision),
    /// it starts at zero for every medium in memory.
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// Makes `keys` the bank's keys: after the user compared their hash
    /// value with the bank's INI letter (HBCI B.3.1.1.2), or after a new
    /// first initialisation.
    pub fn trust_bank_keys(&self, keys: VerifiedBankKeys) {
        let mut inner = self.lock();
        inner.bank = Some(keys.into_keys());
        inner.changed();
    }

    /// Records the bank's confirmation of a lock (HBCI B.6.2.4): from now on
    /// the medium signs nothing.
    pub(crate) fn mark_locked(&self) {
        let mut inner = self.lock();
        if !inner.locked {
            inner.locked = true;
            inner.changed();
        }
    }

    /// Adopts `key` as the bank's key of `role`: a newer key that an answer
    /// signed with the bank's trusted signing key announced (HBCI
    /// B.3.1.1.3). Without bank keys there is nothing to replace; the
    /// announcement is then ignored.
    pub(crate) fn adopt_bank_key(&self, role: KeyRole, key: BankKey) {
        let mut inner = self.lock();
        let Some(current) = inner.bank.clone() else { return };
        let adopted = match role {
            KeyRole::Encryption => BankKeys::new(key, current.signing().cloned()),
            KeyRole::Signing => BankKeys::new(current.encryption().clone(), Some(key)),
        };
        if adopted != current {
            inner.bank = Some(adopted);
            inner.changed();
        }
    }

    /// The user's current signing key, unless the medium is locked (HBCI
    /// B.3.2: the keys are invalid after a lock).
    pub(crate) fn signing_key(&self) -> Option<UserKey> {
        let inner = self.lock();
        (!inner.locked).then(|| inner.signing.clone())
    }

    /// The user's encryption key, current or staged, that the key name of a
    /// bank message names (HBCI B.5.3 "Schlüsselname"): during a key change
    /// the bank already answers with the new key (B.3.1.1.3).
    pub(crate) fn decryption_key(&self, id: KeyId) -> Option<UserKey> {
        let inner = self.lock();
        [Some(&inner.encryption), inner.staged_encryption.as_ref()]
            .into_iter()
            .flatten()
            .find(|key| key.id == id)
            .cloned()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Nothing panics while holding the lock; a poisoned lock still holds
        // a consistent value.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for SecurityMedium {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.lock();
        f.debug_struct("SecurityMedium")
            .field("profile", &format_args!("{}", self.profile()))
            .field("signing", &format_args!("{}", inner.signing.id))
            .field("encryption", &format_args!("{}", inner.encryption.id))
            .field("bank_keys", &inner.bank.is_some())
            .field("locked", &inner.locked)
            .finish_non_exhaustive()
    }
}
