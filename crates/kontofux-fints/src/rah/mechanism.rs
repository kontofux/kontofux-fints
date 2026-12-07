//! The RAH-10 mechanism: signing and encrypting customer messages, opening
//! and verifying the bank's (see the module documentation of
//! [`crate::rah`] for the values it writes).

use std::fmt;

use super::medium::SecurityMedium;
use super::{open, seal};
use crate::env::Env;
use crate::limits::Limits;
use crate::sealed;
use crate::security::{Body, ClearText, Mechanism, Opened, SealMeta, SealedBody, SecurityError, SecurityProfile};
use crate::v3::message::Frame;

/// RAH-10 with the keys of a security medium (HBCI B.1.5).
///
/// Borrows the medium for the duration of one message.
pub struct Rah<'a> {
    medium: &'a SecurityMedium,
    /// The bounds the decrypted content of a bank message is read within.
    limits: Limits,
}

impl fmt::Debug for Rah<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rah").field("profile", &self.medium.profile()).finish()
    }
}

impl<'a> Rah<'a> {
    /// RAH-10 with the keys of `medium`.
    pub fn new(medium: &'a SecurityMedium) -> Self {
        Self { medium, limits: Limits::default() }
    }

    /// The same mechanism reading the decrypted content of a bank message
    /// within `limits` (those of the access).
    #[must_use]
    pub(crate) fn within(mut self, limits: &Limits) -> Self {
        self.limits = limits.clone();
        self
    }

    /// Judges a bank message without envelope (Formals C.1.3): authentic if
    /// signed with the bank's trusted signing key or from a bank that does
    /// not sign, unauthenticated if unsigned although the bank signs;
    /// [`SecurityError::BadSignature`] if a signature does not verify.
    pub(crate) fn open_clear(&self, message: &Frame<'_>) -> Result<ClearText, SecurityError> {
        open::clear(self.medium, message)
    }
}

impl sealed::Sealed for Rah<'_> {}

impl Mechanism for Rah<'_> {
    /// `RAH:10`.
    fn profile(&self) -> SecurityProfile {
        self.medium.profile()
    }

    /// Signs the body with the user's signing key and encrypts head, body
    /// and tail for the bank's encryption key (HBCI B.5; the layout is in the
    /// module documentation of [`crate::rah`]). Draws, in this
    /// order, 4 bytes of entropy for the control reference and 32 for the
    /// PSS salt; the session key comes from the medium's
    /// [`Cryptography`](super::Cryptography).
    fn seal(&mut self, body: &Body<'_>, meta: &SealMeta, env: &mut Env<'_>) -> Result<SealedBody, SecurityError> {
        seal::seal(self.medium, body, meta, env)
    }

    /// Decrypts the envelope with the user's encryption key that `HNVSK`
    /// names, and verifies the bank's signature with its trusted signing
    /// key (HBCI B.5, C.1.3.2.6 steps A5 to M9). Every failure is a typed
    /// error and nothing of the content is handed out.
    fn open<'m>(&mut self, message: &Frame<'m>) -> Result<Opened<'m>, SecurityError> {
        open::open(self.medium, &self.limits, message)
    }
}
