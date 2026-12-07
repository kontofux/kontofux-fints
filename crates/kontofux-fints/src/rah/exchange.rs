//! What the key-management dialogs give back (HBCI B.6.2): the bank's keys
//! as fetched and as verified, and the outcomes of submitting, changing and
//! locking the user's keys.

use std::fmt;

use super::crypto::{CryptoError, Cryptography};
use super::keys::{BankKeys, KeyHash, KeyId, KeyRole};
use crate::types::Timestamp;

/// The bank's public keys as the first key request returned them (HBCI
/// B.6.2.2): **not trusted yet**.
///
/// Their authenticity comes from outside the protocol (HBCI B.3.1.1.2):
/// the bank's INI letter prints the hash value of its signing key (if it
/// signs) or of its encryption key. Show [`FetchedBankKeys::hash`] to the
/// user next to the letter, or have the user type the letter's value, and
/// pass it to [`FetchedBankKeys::verify`]. Only [`VerifiedBankKeys`] can be
/// put on a security medium.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedBankKeys {
    keys: BankKeys,
    signature: Option<SignedAnswer>,
}

/// The part of the bank's answer its signature covers, and the signature:
/// when the bank signs, the signature over the answer is what makes its
/// encryption key authentic once the signing key is (HBCI B.3.1.1.2 case A,
/// B.6.2.2 "um die Authentizität des Chiffrierschlüssels zu sichern").
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SignedAnswer {
    /// The key the signature head names; `None` for a name no real key has.
    pub(crate) signer: Option<KeyId>,
    pub(crate) signed: Vec<u8>,
    pub(crate) signature: Vec<u8>,
}

impl fmt::Debug for SignedAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedAnswer").field("signer", &self.signer).field("len", &self.signed.len()).finish()
    }
}

impl FetchedBankKeys {
    /// The keys of an answer, with the bank's signature over it if it
    /// signed.
    pub(crate) fn new(keys: BankKeys, signature: Option<SignedAnswer>) -> Self {
        Self { keys, signature }
    }

    /// The keys, unverified.
    pub fn keys(&self) -> &BankKeys {
        &self.keys
    }

    /// Whether the bank signed the answer that carried the keys.
    pub fn is_signed(&self) -> bool {
        self.signature.is_some()
    }

    /// The hash value the bank's INI letter must show: that of
    /// [`BankKeys::letter_key`] (HBCI B.3.1.1.2).
    pub fn hash(&self, crypto: &dyn Cryptography) -> Result<KeyHash, CryptoError> {
        self.keys.letter_key().key().hash(crypto)
    }

    /// Accepts the keys if `letter` is the hash value of the letter key and,
    /// when the bank has a signing key, its signature over the answer
    /// verifies with that key (HBCI B.3.1.1.2, B.6.2.2). A bank that has a
    /// signing key but did not sign the answer is refused.
    pub fn verify(self, letter: &KeyHash, crypto: &dyn Cryptography) -> Result<VerifiedBankKeys, KeyVerificationError> {
        let hash = self.hash(crypto).map_err(KeyVerificationError::Crypto)?;
        if hash != *letter {
            return Err(KeyVerificationError::HashMismatch);
        }
        if let Some(signing) = self.keys.signing() {
            let signed = self.signature.as_ref().filter(|signed| signed.signer == Some(signing.id()));
            let signed = signed.ok_or(KeyVerificationError::BadSignature)?;
            crypto
                .verify(signing.key(), &signed.signed, &signed.signature)
                .map_err(|_| KeyVerificationError::BadSignature)?;
        }
        Ok(VerifiedBankKeys { keys: self.keys })
    }
}

/// Why fetched bank keys were not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyVerificationError {
    /// The hash value from the letter is not the key's: the keys are not
    /// the bank's, or the letter was misread.
    HashMismatch,
    /// The bank has a signing key, but the answer was not signed with it,
    /// or the signature does not verify.
    BadSignature,
    /// The cryptography failed.
    Crypto(CryptoError),
}

impl fmt::Display for KeyVerificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HashMismatch => f.write_str("the hash value does not match the bank's key"),
            Self::BadSignature => f.write_str("the bank's answer is not signed with its signing key"),
            Self::Crypto(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for KeyVerificationError {}

/// Bank keys whose authenticity is established: by
/// [`FetchedBankKeys::verify`], or because they come back from where the
/// application stored them after that, protected against change (an
/// authenticated key file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedBankKeys {
    keys: BankKeys,
}

impl VerifiedBankKeys {
    /// Keys verified earlier, read back from storage that protects them
    /// against change (`kontofux-fints-keys` authenticates its key file).
    /// Never for keys that came from the bank without verification.
    ///
    /// This is the one way round [`FetchedBankKeys::verify`]: the caller
    /// vouches that the keys are those the user compared with the bank's
    /// INI letter. Trusting keys from unauthenticated storage lets whoever
    /// can write it read and forge the bank's messages.
    pub fn from_trusted_storage(keys: BankKeys) -> Self {
        Self { keys }
    }

    /// The keys.
    pub fn keys(&self) -> &BankKeys {
        &self.keys
    }

    pub(crate) fn into_keys(self) -> BankKeys {
        self.keys
    }
}

/// The bank's answer to the first submission of the user's keys (HBCI
/// B.6.2.3, B.3.1.1.2 step 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeysSubmitted {
    /// Whether the bank needs the INI letter (`3310`) or not (`3320`,
    /// certificates); `None` if it said neither (Codes 3310, 3320).
    pub letter_required: Option<bool>,
    /// Whether the bank already activated the keys (`0020` "freigeschaltet")
    /// or only received them (`0010` "entgegengenommen").
    pub activated: bool,
}

/// The bank's answer to a key change (HBCI B.6.2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeysChanged {
    /// The roles whose keys changed; the medium now uses the new keys
    /// (HBCI B.3.1.1.3).
    pub roles: Vec<KeyRole>,
    /// Whether the bank had taken the change already, before this call: an
    /// earlier change whose answer was lost, or whose result was not kept
    /// (HBCI B.6.2.1 Hinweis). The change was then recognised, not sent
    /// again, and the signature ids go on above every id used (instead of
    /// restarting at 1, which the bank may have seen already).
    pub already_in_effect: bool,
}

/// Sperrenkennzeichen: why the keys are locked (HBCI D, B.6.1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LockReason {
    /// `1`: the key is compromised.
    Compromised,
    /// `501`: the key is suspected to be compromised.
    SuspectedCompromise,
    /// `999`: other reasons.
    Other,
}

/// The bank's confirmation of a lock (HISSP, HBCI B.6.1.5, B.6.2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct KeysLocked {
    /// The reason the bank recorded.
    pub reason: LockReason,
    /// From when the keys are invalid, if the bank says (HISSP
    /// "Sicherheitsdatum und -uhrzeit").
    pub effective: Option<Timestamp>,
}
