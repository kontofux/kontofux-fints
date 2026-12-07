//! The key-management calls of RAH-10 (HBCI B.6.2): each runs the
//! key-management dialog it needs to its end.

use super::{Access, Store, Transport};
use crate::driver::calls;
use crate::error::Error;
use crate::feedback::Reply;
use crate::rah::{FetchedBankKeys, KeysChanged, KeysLocked, KeysSubmitted, LockReason, SignatureId};
use crate::security::Credentials;

#[cfg_attr(docsrs, doc(cfg(feature = "unstable-rah")))]
impl<T: Transport, S: Store> Access<T, S> {
    /// **Unstable:** not covered by semver (docs/API.md §2); feature
    /// `unstable-rah`.
    ///
    /// Fetches the bank's public keys in the dialog of HBCI B.6.2.2 (neither
    /// signed nor encrypted, so no credentials) and ends it. The answer
    /// brings the bank parameter data as well.
    ///
    /// As [`blocking::Access::fetch_bank_keys`](crate::blocking::Access::fetch_bank_keys), awaiting transport and store.
    pub async fn fetch_bank_keys(&mut self) -> Result<Reply<FetchedBankKeys>, Error> {
        let next = calls::fetch_bank_keys(&mut self.machine);
        self.run(next).await
    }

    /// **Unstable:** not covered by semver (docs/API.md §2); feature
    /// `unstable-rah`.
    ///
    /// Submits the user's public keys for the first time (HBCI B.6.2.3) and
    /// ends the dialog. The medium in `credentials` must hold the verified
    /// bank keys. Then print the INI letter
    /// ([`IniLetter`](crate::rah::IniLetter)) if the bank asks for
    /// it, and synchronise once the bank activated the keys (HBCI B.3.1.1.2).
    ///
    /// As [`blocking::Access::submit_keys`](crate::blocking::Access::submit_keys), awaiting transport and store.
    pub async fn submit_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysSubmitted>, Error> {
        let next = calls::submit_keys(&mut self.machine, credentials);
        self.run(next).await
    }

    /// **Unstable:** not covered by semver (docs/API.md §2); feature
    /// `unstable-rah`.
    ///
    /// Asks the bank for the highest signature id it has seen and raises the
    /// medium's counter above it (Formals C.8, mode 2), in a dialog of its
    /// own: for a medium restored from an older copy. The reply carries the
    /// bank's highest id, `None` if it has seen none.
    ///
    /// As [`blocking::Access::synchronize_signature_id`](crate::blocking::Access::synchronize_signature_id), awaiting transport and store.
    pub async fn synchronize_signature_id(
        &mut self,
        credentials: &Credentials,
    ) -> Result<Reply<Option<SignatureId>>, Error> {
        let next = calls::synchronize_signature_id(&mut self.machine, credentials);
        self.run(next).await
    }

    /// **Unstable:** not covered by semver (docs/API.md §2); feature
    /// `unstable-rah`.
    ///
    /// Changes the user's keys to the keys staged on the medium (HBCI
    /// B.6.2.1) in a dialog of its own. Save the medium before and after.
    ///
    /// As [`blocking::Access::change_keys`](crate::blocking::Access::change_keys), awaiting transport and store.
    pub async fn change_keys(&mut self, credentials: &Credentials) -> Result<Reply<KeysChanged>, Error> {
        let next = calls::change_keys(&mut self.machine, credentials);
        self.run(next).await
    }

    /// **Unstable:** not covered by semver (docs/API.md §2); feature
    /// `unstable-rah`.
    ///
    /// Locks all the user's keys (HBCI B.6.2.4) in a dialog of its own.
    ///
    /// As [`blocking::Access::lock_keys`](crate::blocking::Access::lock_keys), awaiting transport and store.
    pub async fn lock_keys(
        &mut self,
        credentials: &Credentials,
        reason: LockReason,
    ) -> Result<Reply<KeysLocked>, Error> {
        let next = calls::lock_keys(&mut self.machine, credentials, reason);
        self.run(next).await
    }
}
