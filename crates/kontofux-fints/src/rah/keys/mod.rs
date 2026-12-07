//! The values of RAH-10 key management: key names, public keys, their hash
//! values for the INI letter, signature ids and session keys (HBCI B.3.1,
//! B.6.1, D).
//!
//! | Module | Values |
//! |---|---|
//! | here | key roles and names ([`KeyId`]), the owner, the bank's keys |
//! | `public` | public keys and their hash values ([`PublicKey`], [`KeyHash`]) |
//! | `message` | what each message uses: [`SignatureId`], [`SessionKey`] |

mod message;
mod public;

use std::fmt;

pub use self::message::{SessionKey, SignatureId};
pub use self::public::{KeyHash, PublicKey};
use crate::setup::AccessId;
use crate::types::{BankCode, InvalidReason, InvalidValue, UserId};
use crate::v3::segment::security::{KeyKind, KeyName};
/// The role of a key pair. RAH-10 has two pairs per side, a signing and an
/// encryption pair (HBCI B.3.1 "Schlüsselarten"); the DS key of RAH-7 needs
/// a bank signature card and is not modelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyRole {
    /// Signierschlüssel (`S`): signs messages (HBCI B.2.1).
    Signing,
    /// Chiffrierschlüssel (`V`): encrypts session keys (HBCI B.2.2).
    Encryption,
}

impl KeyRole {
    /// Both roles, signing first.
    pub const ALL: [Self; 2] = [Self::Signing, Self::Encryption];

    /// The Schlüsselart of a key name (HBCI D): `S` or `V`.
    pub fn kind(self) -> KeyKind {
        match self {
            Self::Signing => KeyKind::Signing,
            Self::Encryption => KeyKind::Encryption,
        }
    }
}

/// Schlüsselnummer and Schlüsselversion of a key name (`num ..3` each,
/// HBCI D "Schlüsselname").
///
/// `999` is reserved in both: it names the bank's current key while the
/// customer knows none (HBCI B.3.1 "Schlüsselnamen", B.6.1.2) and the
/// user's current key in a lock without the medium (B.6.2.4); it is never
/// the number or version of a real key. A key change raises the version
/// (B.6.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId {
    number: u16,
    version: u16,
}

impl KeyId {
    /// The reserved `999:999`: "the current key, whichever it is".
    pub const CURRENT: Self = Self { number: 999, version: 999 };
    /// The first key of a new medium: number 1, version 1.
    pub const FIRST: Self = Self { number: 1, version: 1 };

    /// A real key: number and version each `1..=998`.
    pub fn new(number: u16, version: u16) -> Result<Self, InvalidValue> {
        let real = |value: u16| (1..=998).contains(&value);
        if real(number) && real(version) {
            Ok(Self { number, version })
        } else {
            Err(InvalidValue::new("key number or version", InvalidReason::OutOfRange))
        }
    }

    /// The Schlüsselnummer.
    pub fn number(self) -> u16 {
        self.number
    }

    /// The Schlüsselversion.
    pub fn version(self) -> u16 {
        self.version
    }

    /// The real key a key name names (HBCI D "Schlüsselname"): `None` for
    /// a number or version no real key has.
    pub(crate) fn named(name: &KeyName) -> Option<Self> {
        Self::new(u16::try_from(name.number.get()).ok()?, u16::try_from(name.version.get()).ok()?).ok()
    }

    /// Whether this is the reserved [`KeyId::CURRENT`].
    pub fn is_current_placeholder(self) -> bool {
        self == Self::CURRENT
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.number, self.version)
    }
}

/// Why a public key is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidKey {
    /// The modulus is not between [`PublicKey::MIN_BITS`] and
    /// [`PublicKey::MAX_BITS`] bits long.
    Size {
        /// The length of the modulus without leading zero bits.
        bits: usize,
    },
    /// The public exponent is not 65537 (HBCI B.3.1.1 "Schlüsselgenerierung
    /// bei RAH", step 2).
    Exponent,
}

impl fmt::Display for InvalidKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size { bits } => write!(f, "an RSA modulus of {bits} bits is not accepted"),
            Self::Exponent => f.write_str("the public exponent is not 65537"),
        }
    }
}

impl std::error::Error for InvalidKey {}

/// Whose keys a medium holds: one user at one bank (HBCI B.3.1
/// "Schlüsselnamen": country, bank code and user id name every key).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyOwner {
    bank: BankCode,
    user: UserId,
}

impl KeyOwner {
    /// The user `user` at `bank`.
    pub fn new(bank: BankCode, user: UserId) -> Self {
        Self { bank, user }
    }

    /// The owner of the keys of `access`. The customer id plays no part in
    /// key names.
    pub fn of(access: &AccessId) -> Self {
        Self::new(access.bank().clone(), access.user().clone())
    }

    /// The bank.
    pub fn bank(&self) -> &BankCode {
        &self.bank
    }

    /// The user id.
    pub fn user(&self) -> &UserId {
        &self.user
    }
}

/// One public key of the bank with its name (HIISA, HBCI B.6.1.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankKey {
    id: KeyId,
    holder: UserId,
    key: PublicKey,
}

impl BankKey {
    /// The key `key`, named `id`, with `holder` as the Benutzerkennung of
    /// the bank's key name, as HIISA reports it (HBCI B.6.2.2: "In der
    /// Rückmeldung wird dem Kunden die korrekte Benutzerkennung des
    /// Kreditinstituts mitgeteilt").
    pub fn new(id: KeyId, holder: UserId, key: PublicKey) -> Self {
        Self { id, holder, key }
    }

    /// Number and version.
    pub fn id(&self) -> KeyId {
        self.id
    }

    /// The Benutzerkennung in the bank's key name.
    pub fn holder(&self) -> &UserId {
        &self.holder
    }

    /// The public key.
    pub fn key(&self) -> &PublicKey {
        &self.key
    }
}

/// The bank's public keys: always an encryption key, a signing key if the
/// bank signs its messages (HBCI B.3.1.1.2 cases A and B, B.6.2.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankKeys {
    encryption: BankKey,
    signing: Option<BankKey>,
}

impl BankKeys {
    /// The keys of a bank that signs its messages with `signing`, or of one
    /// that does not (`None`).
    pub fn new(encryption: BankKey, signing: Option<BankKey>) -> Self {
        Self { encryption, signing }
    }

    /// The key the user's messages are encrypted with.
    pub fn encryption(&self) -> &BankKey {
        &self.encryption
    }

    /// The key the bank's messages are signed with; `None` if the bank does
    /// not sign (HBCI B.4: "Die Signatur von Kreditinstitutsnachrichten ist
    /// optional").
    pub fn signing(&self) -> Option<&BankKey> {
        self.signing.as_ref()
    }

    /// The key the bank's INI letter confirms: the signing key if the bank
    /// signs, else the encryption key (HBCI B.3.1.1.2, case A and B).
    pub fn letter_key(&self) -> &BankKey {
        self.signing.as_ref().unwrap_or(&self.encryption)
    }
}
