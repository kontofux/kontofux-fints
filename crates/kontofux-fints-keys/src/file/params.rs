//! What protects a key file: the passphrase and the cost of deriving the
//! file's key from it, and why a key file could not be made or read.

use std::fmt;

use kontofux_fints::rah::{CryptoError, MediumError};
use zeroize::Zeroizing;

use crate::key::KeyError;

/// The passphrase of a key file: freely chosen by the user, entered by hand
/// (HBCI B.2.3: "unter Einbeziehung eines vom Benutzer frei wählbaren
/// Kennwortes"). Erased when dropped; `Debug` prints nothing of it.
///
/// The key is derived from the passphrase's UTF-8 bytes exactly as given:
/// no trimming, no Unicode normalisation. A passphrase with umlauts or
/// accents can reach the application precomposed (`ü`, NFC) on one
/// platform and decomposed (`u` and a combining diaeresis, NFD) on another,
/// and the two do not open the same file. An application that may run on
/// several platforms, or move a key file between them, normalises the
/// passphrase to NFC before it hands it over, whenever it asks for it.
pub struct Passphrase(Zeroizing<String>);

impl Passphrase {
    /// The passphrase `text`; an empty one is refused
    /// ([`KeyFileError::EmptyPassphrase`]).
    pub fn new(text: String) -> Result<Self, KeyFileError> {
        let text = Zeroizing::new(text);
        if text.is_empty() {
            return Err(KeyFileError::EmptyPassphrase);
        }
        Ok(Self(text))
    }

    /// The passphrase's bytes, for the key derivation.
    pub(crate) fn expose(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Passphrase(***)")
    }
}

/// The cost of deriving the file's key from the passphrase with Argon2id
/// (RFC 9106), as stored in the file's header.
///
/// The default is RFC 9106's second recommended option (64 MiB, 3 passes, 4
/// lanes). Values outside the limits below are refused when creating a file
/// and when reading one, so that a file can neither make the reader spend
/// unbounded memory or time nor talk it down to a weak derivation.
///
/// The header is read before the passphrase is checked, so its parameters
/// are untrusted input. The memory ceiling, 256 MiB, is four times the
/// default: room for a file made with a stronger setting, and still an
/// allocation that a phone or a single-board computer running a banking
/// application can make. A higher ceiling would let a crafted file make the
/// reader allocate (and on such a device be killed by the out-of-memory
/// handler) before anything is authenticated. Lanes add no memory and, as
/// the derivation runs on one thread, no time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KdfParams {
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
}

impl KdfParams {
    /// The least memory accepted: 19 MiB.
    pub const MIN_MEMORY_KIB: u32 = 19 * 1024;
    /// The most memory accepted: 256 MiB (see above).
    pub const MAX_MEMORY_KIB: u32 = 256 * 1024;
    /// The fewest passes accepted.
    pub const MIN_ITERATIONS: u32 = 2;
    /// The most passes accepted.
    pub const MAX_ITERATIONS: u32 = 10;
    /// The most lanes accepted.
    pub const MAX_PARALLELISM: u32 = 16;

    /// The parameters, if within the limits.
    pub fn new(memory_kib: u32, iterations: u32, parallelism: u32) -> Result<Self, KeyFileError> {
        let within = (Self::MIN_MEMORY_KIB..=Self::MAX_MEMORY_KIB).contains(&memory_kib)
            && (Self::MIN_ITERATIONS..=Self::MAX_ITERATIONS).contains(&iterations)
            && (1..=Self::MAX_PARALLELISM).contains(&parallelism);
        if within { Ok(Self { memory_kib, iterations, parallelism }) } else { Err(KeyFileError::UnsupportedParameters) }
    }

    /// Memory in KiB.
    pub fn memory_kib(&self) -> u32 {
        self.memory_kib
    }

    /// Passes over the memory.
    pub fn iterations(&self) -> u32 {
        self.iterations
    }

    /// Lanes.
    pub fn parallelism(&self) -> u32 {
        self.parallelism
    }
}

impl Default for KdfParams {
    fn default() -> Self {
        Self { memory_kib: 64 * 1024, iterations: 3, parallelism: 4 }
    }
}

/// Why a key file could not be made, read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyFileError {
    /// The bytes are not a key file of this crate.
    NotAKeyFile,
    /// A key file of a format version this release does not read.
    UnsupportedVersion(u8),
    /// The passphrase is empty: a key file is never protected by nothing.
    EmptyPassphrase,
    /// The signing and the encryption key pair are the same: RAH-10 wants
    /// two pairs (HBCI B.3.1: "dringend empfohlen").
    SameKeyPair,
    /// The derivation or encryption named in the header is unknown, or its
    /// parameters are outside the limits of [`KdfParams`], or the salt is
    /// not 16 to 64 bytes long. Checked before anything is derived.
    UnsupportedParameters,
    /// The file does not open with this passphrase: the passphrase is wrong,
    /// or the file was changed (the two cannot be told apart).
    WrongPassphrase,
    /// The file opened, but its content is not a valid medium; or, when
    /// writing, the medium holds a key pair that this file did not make.
    Corrupt,
    /// The file is larger than a key file can be (1 MiB).
    TooLarge,
    /// The medium kept changing while it was being written (a dialog was
    /// running on it): write it between the calls of an access.
    Busy,
    /// A key could not be made or read.
    Key(KeyError),
    /// The medium refused.
    Medium(MediumError),
    /// The cryptography failed.
    Crypto(CryptoError),
    /// The entropy source failed.
    Entropy,
}

impl fmt::Display for KeyFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAKeyFile => f.write_str("not a key file"),
            Self::UnsupportedVersion(version) => write!(f, "key file format {version} is not supported"),
            Self::EmptyPassphrase => f.write_str("the passphrase is empty"),
            Self::SameKeyPair => f.write_str("the signing and the encryption key pair are the same"),
            Self::UnsupportedParameters => f.write_str("the key file's protection parameters are not supported"),
            Self::WrongPassphrase => f.write_str("wrong passphrase, or the key file was changed"),
            Self::Corrupt => f.write_str("the key file is damaged"),
            Self::TooLarge => f.write_str("the key file is too large"),
            Self::Busy => f.write_str("the keys changed while the key file was written"),
            Self::Key(error) => error.fmt(f),
            Self::Medium(error) => error.fmt(f),
            Self::Crypto(error) => error.fmt(f),
            Self::Entropy => f.write_str("no entropy available"),
        }
    }
}

impl std::error::Error for KeyFileError {}

impl From<KeyError> for KeyFileError {
    fn from(error: KeyError) -> Self {
        Self::Key(error)
    }
}

impl From<CryptoError> for KeyFileError {
    fn from(error: CryptoError) -> Self {
        Self::Crypto(error)
    }
}

impl From<MediumError> for KeyFileError {
    fn from(error: MediumError) -> Self {
        Self::Medium(error)
    }
}
