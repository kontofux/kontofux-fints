//! Layer (c): security mechanisms.
//!
//! **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
//!
//! Every authenticated message is wrapped the same way for all mechanisms:
//! an encryption head (`HNVSK`) and the data (`HNVSD`), which contains the
//! signature head (`HNSHK`), the order segments and the signature tail
//! (`HNSHA`). PIN/TAN uses the same envelope with placeholder values and
//! carries PIN and TAN in the signature tail, so that personalised messages
//! have one structure for all security methods (PINTAN B.1).
//!
//! [`Mechanism`] is the seam. It is **sealed**: both mechanisms, PIN/TAN
//! ([`PinTan`]) and RAH-10 with a key file ([`rah`](crate::rah)), live in this crate,
//! and what is implemented outside it is the cryptography of RAH-10
//! ([`Cryptography`](crate::rah::Cryptography), [`PrivateKey`](crate::rah::PrivateKey)). Key-based security with a
//! chip card would need a two-phase seal (the engine yields the data to
//! sign, a device signs outside the engine, the engine continues); sealing
//! keeps that change non-breaking, and for the same reason the parameter
//! types of the trait are opaque (docs/ARCHITECTURE.md §6, §6.1).
//!
//! # The PIN/TAN envelope
//!
//! The canonical customer message under PIN/TAN, as the engine writes it
//! (`<now>` is [`Env::now`], `<system id>` the access's system id or `0`
//! during a synchronisation, `<user>` the user id):
//!
//! ```text
//! HNHBK:1:3+<size>+300+<dialog id>+<number>'
//! HNVSK:998:3+PIN:<v>+998+1+1::<system id>+1:<date>:<time>+2:2:13:@8@<8 zero bytes>:5:1+280:<bank code>:<user>:V:0:0+0'
//! HNVSD:999:1+@<len>@HNSHK:2:4+PIN:<v>+<function>+<reference>+1+1+1::<system id>+1+1:<date>:<time>+1:999:1+6:10:16+280:<bank code>:<user>:S:0:0'
//!   …order segments…
//!   HNSHA:<n>:2+<reference>++<pin>[:<tan>]''
//! HNHBS:<n+1>:1+<number>'
//! ```
//!
//! - `<v>` is `1` with the one-step method and `2` with a two-step method;
//!   `<function>` is `999` or the method's number `900` to `997` (PINTAN
//!   B.9.1, B.9.4).
//! - Key number and version are the filler `0`, the algorithm groups carry
//!   the fillers of PINTAN B.9.5 to B.9.9, compression is `0`, the
//!   encryption function is `998` (clear text under TLS, B.9.8).
//! - The signature id (Sicherheitsreferenznummer) is the filler `1`: PIN/TAN
//!   needs none (PINTAN B.7).
//! - The control reference (Sicherheitskontrollreferenz, `an ..14`, never
//!   `0`) links head and tail. It is `1 +` the big-endian `u32` of four bytes
//!   of [`Env::entropy`], in decimal. Sealing a message draws exactly these
//!   four bytes and nothing else, so a recorded dialog replays byte for byte
//!   with a deterministic entropy source.
//! - A TAN goes into the tail of the message that carries HKTAN with TAN
//!   process 2 (process variant 2) or of the order itself (variant 1); every
//!   other tail carries the PIN only (PINTAN B.4.3.3, B.9.7).
//!
//! [`Mechanism::open`] accepts the frame of a bank message with the
//! PIN/TAN envelope ([`Frame`]) and hands out its content; PIN/TAN bank
//! messages carry no signature (PINTAN B.7). A bank message without envelope
//! is the engine's business: a bank answers a message it could not process
//! in clear text (Formals B.7.6), so the engine reads such an answer without
//! opening it.
//!
//! # Selecting the mechanism
//!
//! The engine never names a mechanism. One crate-private function maps the
//! [`Credentials`] of a dialog to theirs, and the engine uses it both to
//! seal every request and to open every answer, with the credentials that
//! [`Transmit::receive`](crate::dialog::Transmit::receive) takes like the
//! calls that build requests (docs/ARCHITECTURE.md §6, "The seam"). Each
//! mechanism is a module (`pintan`, [`rah`](crate::rah)), a variant of [`Credentials`]
//! and an arm of that function.

mod credentials;
pub(crate) mod heads;
mod parts;
mod pintan;
mod select;

use std::fmt;

use crate::env::{EntropyError, Env};
use crate::sealed;
use crate::v3::message::Frame;
use crate::v3::segment::EncodeError;

pub use self::credentials::Credentials;
pub(crate) use self::credentials::Secret;
pub use self::parts::{Body, Opened, SealMeta, SealedBody};
pub(crate) use self::parts::{ClearText, Sealing, control_reference};
pub use self::pintan::PinTan;
pub(crate) use self::select::{open_unkeyed, select};
use crate::rah::{CryptoError, MediumError};

/// The number of the first order segment of a signed message: the signature
/// head is segment 2 (HBCI B.5, PINTAN B.9).
pub(crate) const FIRST_BODY_SEGMENT: u16 = 3;

/// The family of a security profile ("Sicherheitsverfahren").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SecurityMethod {
    /// PIN/TAN: no cryptography on protocol level, HTTPS on transport level.
    Pin,
    /// RSA signatures with AES encryption ("RAH"): RAH-10 with a software
    /// key (module `rah`).
    Rah,
}

/// A security profile: method and version, for example `PIN:2` or `RAH:10`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SecurityProfile {
    /// The method.
    pub method: SecurityMethod,
    /// The version of the method.
    pub version: u8,
}

impl fmt::Display for SecurityProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let method = match self.method {
            SecurityMethod::Pin => "PIN",
            SecurityMethod::Rah => "RAH",
        };
        write!(f, "{method}:{}", self.version)
    }
}

/// Why a message could not be sealed or opened.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SecurityError {
    /// The entropy source failed.
    Entropy(EntropyError),
    /// A bank message lacks the security envelope it must have, or the
    /// envelope does not fit the dialog.
    InvalidEnvelope,
    /// The message could not be written: a value of the envelope is not
    /// representable (an identifier too long, too many segments).
    Encode(EncodeError),
    /// A bank message the user's trusted bank signing key must have signed
    /// carries no signature (HBCI B.5; docs/ARCHITECTURE.md §6.1). Nothing
    /// of it was applied.
    Unsigned,
    /// The signature of a bank message does not verify with the bank's
    /// trusted signing key, or head and tail do not belong together. Nothing
    /// of it was applied.
    BadSignature,
    /// A bank message could not be decrypted; deliberately without detail
    /// (HBCI B.2.2). Nothing of it was applied.
    Undecryptable,
    /// A bank message is encrypted for a key of the user that the medium
    /// does not hold (HBCI B.5.3 "Schlüsselname").
    UnknownKey,
    /// The medium has no verified bank keys yet: fetch and verify them
    /// first (HBCI B.3.1.1.2).
    NoBankKeys,
    /// The bank delivered a public key that RAH-10 does not allow (size,
    /// exponent, HBCI B.1.2, B.3.1.1) or named it impossibly (key number or
    /// version `999` or `0`, HBCI D "Schlüsselname").
    InvalidBankKey,
    /// The bank confirmed a lock of the user's keys: the medium signs no
    /// more (HBCI B.3.2).
    Locked,
    /// The medium refused (signature ids used up, a key change in an
    /// impossible state).
    Medium(MediumError),
    /// The cryptography failed while sealing (signing, encrypting).
    Crypto(CryptoError),
    /// The bank could not decrypt the message: return code 9030 "Fehler bei
    /// Entschlüsselung" in a key dialog. The bank no longer holds the
    /// encryption key the medium knows (HBCI B.3.1.1.3, "Routinemäßige
    /// Schlüsseländerung des Kreditinstituts"). Fetch the bank's keys again
    /// (`fetch_bank_keys`), verify them with the bank's new INI letter and
    /// put them on the medium (`rah::SecurityMedium::trust_bank_keys`).
    BankKeysOutdated,
}

impl fmt::Display for SecurityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Entropy(error) => error.fmt(f),
            Self::InvalidEnvelope => f.write_str("the security envelope of the bank's message is invalid"),
            Self::Encode(error) => write!(f, "the security envelope cannot be written: {error}"),
            Self::Unsigned => f.write_str("the bank's message is not signed"),
            Self::BadSignature => f.write_str("the signature of the bank's message is invalid"),
            Self::Undecryptable => f.write_str("the bank's message cannot be decrypted"),
            Self::UnknownKey => f.write_str("the bank's message is encrypted for an unknown key"),
            Self::NoBankKeys => f.write_str("the bank's keys are not known yet"),
            Self::InvalidBankKey => f.write_str("the bank delivered a key RAH-10 does not allow"),
            Self::Locked => f.write_str("the keys are locked"),
            Self::Medium(error) => error.fmt(f),
            Self::Crypto(error) => error.fmt(f),
            Self::BankKeysOutdated => f.write_str("the bank no longer holds the encryption key the medium knows"),
        }
    }
}

impl std::error::Error for SecurityError {}

impl From<EntropyError> for SecurityError {
    fn from(error: EntropyError) -> Self {
        Self::Entropy(error)
    }
}

impl From<MediumError> for SecurityError {
    fn from(error: MediumError) -> Self {
        Self::Medium(error)
    }
}

impl From<CryptoError> for SecurityError {
    fn from(error: CryptoError) -> Self {
        Self::Crypto(error)
    }
}

impl From<EncodeError> for SecurityError {
    fn from(error: EncodeError) -> Self {
        Self::Encode(error)
    }
}

/// A security mechanism: wraps customer messages and unwraps bank messages.
///
/// Sealed: implemented only in this crate (see the module documentation).
pub trait Mechanism: sealed::Sealed {
    /// The security profile announced in the message.
    fn profile(&self) -> SecurityProfile;

    /// Wraps the order segments of one customer message.
    fn seal(&mut self, body: &Body<'_>, meta: &SealMeta, env: &mut Env<'_>) -> Result<SealedBody, SecurityError>;

    /// Unwraps the envelope of a bank message (decrypting and verifying
    /// where the mechanism does) and checks that it fits the dialog. Only
    /// for a message with an envelope ([`Frame::is_encrypted`]).
    fn open<'a>(&mut self, message: &Frame<'a>) -> Result<Opened<'a>, SecurityError>;
}
