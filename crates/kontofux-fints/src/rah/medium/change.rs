//! A change of the user's keys on the medium (HBCI B.3.1.1.3, B.6.2.1):
//! staging new keys, and making them current when the bank confirms the
//! change or shows that it took it already (B.6.2.1 Hinweis).

use super::{MediumError, SecurityMedium, UserKey};
use crate::rah::keys::{KeyId, KeyRole, SignatureId};

impl SecurityMedium {
    /// Stages a new key pair of `role` for a key change (HBCI B.3.1.1.3,
    /// B.6.2.1): its version must be higher than the current key's. The
    /// medium keeps signing with the current keys until the bank confirms
    /// the change. **Save the medium before sending the change**: once the
    /// bank accepted it, only the new private key opens its answers.
    ///
    /// A key staged for `role` already is never replaced
    /// ([`MediumError::AlreadyStaged`]): a change may have reached the bank
    /// although its answer did not arrive, and then only that key is valid.
    /// Complete the change with `change_keys`, which recognises a change
    /// the bank made already (HBCI B.6.2.1 Hinweis), or discard it first.
    pub fn stage_key(&self, role: KeyRole, key: UserKey) -> Result<(), MediumError> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let (current, staged) = match role {
            KeyRole::Signing => (&inner.signing, &mut inner.staged_signing),
            KeyRole::Encryption => (&inner.encryption, &mut inner.staged_encryption),
        };
        if staged.is_some() {
            return Err(MediumError::AlreadyStaged);
        }
        if key.id.version() <= current.id.version() {
            return Err(MediumError::NotANewerKey);
        }
        *staged = Some(key);
        inner.changed();
        Ok(())
    }

    /// Drops a staged key change that was never sent, or that the bank
    /// refused. **Only then**: a change the bank took makes the staged keys
    /// the only valid ones. Refused with [`MediumError::StagedInUse`] once
    /// the bank answered for the staged encryption key; `change_keys`
    /// completes such a change.
    pub fn discard_staged(&self) -> Result<(), MediumError> {
        let mut inner = self.lock();
        if inner.staged_signing.is_none() && inner.staged_encryption.is_none() {
            return Err(MediumError::NothingStaged);
        }
        if inner.staged_in_use {
            return Err(MediumError::StagedInUse);
        }
        inner.staged_signing = None;
        inner.staged_encryption = None;
        inner.staged_in_use = false;
        inner.changed();
        Ok(())
    }

    /// Makes the staged keys current: the bank confirmed the key change
    /// (HBCI B.3.1.1.3, B.6.2.1). Returns the roles that changed, signing
    /// first.
    ///
    /// The signature ids restart at 1 only with a new signing key: the list
    /// of signature ids is kept "je Signaturschlüsselpaar" and key pairs
    /// change "unabhängig voneinander" (HBCI B.4, B.3.1.1.3), so after a
    /// change of the encryption key alone the bank may still hold the ids
    /// the unchanged signing key used. Going on is safe either way: gaps
    /// are allowed, repeats are not.
    pub(crate) fn commit_staged(&self) -> Result<Vec<KeyRole>, MediumError> {
        self.make_staged_current(true)
    }

    /// Makes the staged keys current because the bank shows that it took
    /// the change already (HBCI B.6.2.1 Hinweis): it opened a dialog signed
    /// with the staged signing key, or answered for the staged encryption
    /// key. Unlike [`SecurityMedium::commit_staged`] the signature ids go on
    /// from the counter: the new key may have signed before (the end of the
    /// change's own dialog), and gaps are allowed where repeats are not
    /// (HBCI B.4). Returns the roles that changed, signing first.
    pub(crate) fn adopt_staged(&self) -> Result<Vec<KeyRole>, MediumError> {
        self.make_staged_current(false)
    }

    /// Moves the staged keys to current; with `restart_ids`, a new signing
    /// key starts the signature ids at 1.
    fn make_staged_current(&self, restart_ids: bool) -> Result<Vec<KeyRole>, MediumError> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        let mut roles = Vec::new();
        if let Some(key) = inner.staged_signing.take() {
            inner.signing = key;
            roles.push(KeyRole::Signing);
        }
        if let Some(key) = inner.staged_encryption.take() {
            inner.encryption = key;
            roles.push(KeyRole::Encryption);
        }
        if roles.is_empty() {
            return Err(MediumError::NothingStaged);
        }
        if restart_ids && roles.contains(&KeyRole::Signing) {
            inner.next_signature_id = SignatureId::FIRST;
            inner.reserved_signature_id = SignatureId::FIRST;
        }
        inner.staged_in_use = false;
        inner.changed();
        Ok(roles)
    }

    /// Whether an authentic bank answer was encrypted for the staged
    /// encryption key since it was staged or the medium was loaded.
    pub(crate) fn staged_in_use(&self) -> bool {
        self.lock().staged_in_use
    }

    /// Records that an authentic bank answer was encrypted for the staged
    /// encryption key `id` (HBCI B.3.1.1.3: the bank "verwendet ihn ab
    /// sofort").
    pub(crate) fn note_answer_for(&self, id: KeyId) {
        let mut inner = self.lock();
        if inner.staged_encryption.as_ref().is_some_and(|staged| staged.id == id) {
            inner.staged_in_use = true;
        }
    }

    /// The staged signing key, unless the medium is locked: what a probe of
    /// a key change signs with (HBCI B.6.2.1 Hinweis).
    pub(crate) fn staged_signing_key(&self) -> Option<UserKey> {
        let inner = self.lock();
        inner.staged_signing.clone().filter(|_| !inner.locked)
    }
}
