//! What each message of RAH-10 uses: the signature id the bank checks
//! against double submission, and the one-time session key (HBCI B.2.2,
//! B.4, D).

use std::fmt;

use zeroize::Zeroize;

use crate::types::{InvalidReason, InvalidValue};

/// A signature id ("Signatur-ID", Sicherheitsreferenznummer, `num ..16`,
/// HBCI B.4 "Doppeleinreichungskontrolle", D): the counter of the user's
/// signatures that the bank checks against double submission.
///
/// The medium counts it ([`crate::rah::SecurityMedium`]); a key change restarts
/// it at 1 (HBCI B.3.1.1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignatureId(u64);

impl SignatureId {
    /// The first signature id of a key.
    pub const FIRST: Self = Self(1);
    /// The reserved value of a signature-id synchronisation (Formals C.8):
    /// it does not count as a signature id of the medium.
    pub const SYNCHRONISATION: Self = Self(9_999_999_999_999_999);
    /// The largest signature id a medium can sign with.
    pub const LAST: Self = Self(9_999_999_999_999_998);

    /// A signature id `1..=9999999999999998`; the largest value of `num ..16`
    /// is reserved ([`SignatureId::SYNCHRONISATION`]).
    pub fn new(value: u64) -> Result<Self, InvalidValue> {
        if (1..Self::SYNCHRONISATION.0).contains(&value) {
            Ok(Self(value))
        } else {
            Err(InvalidValue::new("signature id", InvalidReason::OutOfRange))
        }
    }

    /// The number.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for SignatureId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The one-time key of one message ("Nachrichtenschlüssel", HBCI B.2.2,
/// B.3.1 "Generierung von Nachrichtenschlüsseln"): 32 random bytes, an
/// AES-256 key. Erased when dropped; `Debug` prints nothing of it.
pub struct SessionKey([u8; 32]);

impl SessionKey {
    /// The length of a session key in bytes.
    pub const LEN: usize = 32;

    /// The key with these bytes.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The key's bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Drop for SessionKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionKey(***)")
    }
}
