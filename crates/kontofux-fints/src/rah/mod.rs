//! RAH-10: RSA signatures and AES-encrypted messages with a password-protected
//!
//! **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-rah`.
//! software key, the security profile of key files in FinTS 3.0 (HBCI B.1.5).
//!
//! # Which profiles, and why only RAH-10
//!
//! The 2024 specification allows exactly three profiles: RAH-7 and RAH-9
//! with a bank signature card, and RAH-10 with a software key ("Andere als
//! die genannten Profile sind nicht zulässig", HBCI B.1.2; D "Version des
//! Sicherheitsverfahrens"). Cards need a reader (hardware, not implemented;
//! the seam for a signing device is docs/ARCHITECTURE.md §6.1). The RDH
//! profiles were removed from the specification in 2018 together with their
//! algorithms (2-key triple DES, ISO 9796 and PKCS#1 v1.5 signatures are
//! "nicht zugelassen", HBCI D); a key file of an RDH profile is replaced by
//! a new RAH-10 medium and a first initialisation.
//!
//! # The core holds no cryptography
//!
//! The protocol is here: which bytes are hashed, signed and encrypted, the
//! segments and their values, the key names, the signature counter, the key
//! management. The cryptography is behind two traits ([`Cryptography`],
//! [`PrivateKey`]) that `kontofux-fints-keys` implements, so that a
//! PIN/TAN application never builds RSA (docs/ARCHITECTURE.md §6.1). The
//! user's side between messages is a [`SecurityMedium`], which
//! [`Credentials::key`](crate::sca::Credentials::key) carries.
//!
//! # The RAH-10 envelope
//!
//! The canonical customer message, as the engine writes it (`<…>` as in
//! [`crate::security`]; `<signature id>` from the medium, see
//! [`SignatureId`]; `<S>`/`<V>` number and version of a key):
//!
//! ```text
//! HNHBK:1:3+<size>+300+<dialog id>+<number>'
//! HNVSK:998:3+RAH:10+4+1+1::<system id>+1:<date>:<time>+2:2:14:@<k>@<encrypted session key>:6:1+280:<bank code>:<bank's user id>:V:<V>+0'
//! HNVSD:999:1+@<len>@<AES-256-CBC of:
//!   HNSHK:2:4+RAH:10+2+<reference>+1+1+1::<system id>+<signature id>+1:<date>:<time>+1:6:1+6:10:19+280:<bank code>:<user>:S:<S>'
//!   …order segments…
//!   HNSHA:<n>:2+<reference>+@<k>@<signature>'>'
//! HNHBS:<n+1>:1+<number>'
//! ```
//!
//! - Signature head (HBCI B.5.1): security function `2` (authentication,
//!   the only one of RAH-10), area `1` (SHM), role `1` (ISS), the system id
//!   as party (`0` during a synchronisation of the system id), hash
//!   algorithm `1:6:1` (owner hashing, SHA-256/SHA-256, IVC), signature
//!   algorithm `6:10:19` (owner signing, RSA, PSS), the user's signing key;
//!   no certificate ("N: bei RAH-10").
//! - Signed are the bytes from the signature head up to and excluding the
//!   signature tail ("Signaturkopf und HBCI-Nutzdaten", HBCI B.5, B.5.1
//!   area `1`), as sent. The signature goes into the tail's
//!   "Validierungsresultat" (B.5.2); the tail has no user signature.
//! - Encryption head (HBCI B.5.3): security function `4`, role `1`, the
//!   algorithm `2:2:14` (owner symmetric, CBC, AES-256) with the session key
//!   encrypted for the bank (`6`, KYP) and the initialisation value `1`
//!   (IVC, the default zero vector; HBCI D "Wert des Algorithmusparameters,
//!   IV": no value allowed), the bank's encryption key by the name its
//!   `HIISA` gave, compression `0`.
//! - Entropy, in this order: 4 bytes for the control reference (as with
//!   PIN/TAN), 32 for the PSS salt. Nothing else, so a recorded dialog
//!   replays byte for byte with a deterministic source and a deterministic
//!   test [`Cryptography`]. The session key comes from
//!   [`Cryptography::new_session_key`], never from the caller's entropy.
//!
//! Variants the key-management dialogs need (HBCI B.6.2, Formals C.1.3):
//! the first request of the bank's keys is neither signed nor encrypted;
//! the dialog end after the first submission and after a lock is encrypted
//! but not signed, its segments numbered from 2; the messages of a
//! signature-id synchronisation, its end included, carry the reserved
//! [`SignatureId::SYNCHRONISATION`] and take no id from the medium.
//!
//! # The bank's messages
//!
//! A bank message is encrypted for the user's encryption key that its
//! `HNVSK` names (current or, during a key change, the new one, HBCI
//! B.3.1.1.3). If the user trusts a bank signing key, every message must be
//! signed with it (`HNSHK` with the bank's key name, `HNSHA` with the
//! signature); an unsigned or wrongly signed message is refused, and nothing
//! of it is applied. A bank without signing key (HBCI B.4) sends unsigned
//! messages. Unencrypted messages are accepted only where the specification
//! has them (Formals C.1.3): the answers to the first key request and to
//! the lock, and otherwise only with failure codes and nothing else (the
//! abort message of Formals B.7.6; the signed dialog end after too many
//! wrong signatures, HBCI B.3.2), so a message in clear text can end a
//! dialog but never report success.
//!
//! The answers of a bank without signing key are authenticated by TLS and
//! by the encryption for the user's key only: nothing on protocol level
//! vouches for one in clear text. Such a refusal of an order leaves the
//! order in doubt, as an unsigned one from a signing bank does.
//!
//! New bank keys in an answer (`HIISA` after a dialog initialisation, HBCI
//! B.3.1.1.3) are adopted when the answer is signed with the trusted
//! signing key; otherwise they are ignored and wait for the user to fetch
//! and verify them with the bank's letter. A bank that can no longer
//! decrypt answers 9030 in clear text: [`SecurityError::BankKeysOutdated`](crate::security::SecurityError::BankKeysOutdated).
//!
//! The encrypted session key is expected as long as the user's modulus
//! (C.1.3.2.5 step 8); a bank that stripped its leading zero bytes is a
//! known risk without a quirk (docs/ARCHITECTURE.md §6.1).

mod crypto;
mod exchange;
mod keys;
mod letter;
mod mechanism;
mod medium;
mod open;
mod seal;

pub use self::crypto::{CryptoError, Cryptography, PrivateKey};
pub use self::exchange::{
    FetchedBankKeys, KeyVerificationError, KeysChanged, KeysLocked, KeysSubmitted, LockReason, VerifiedBankKeys,
};
pub use self::keys::{
    BankKey, BankKeys, InvalidKey, KeyHash, KeyId, KeyOwner, KeyRole, PublicKey, SessionKey, SignatureId,
};
pub use self::letter::IniLetter;
pub use self::mechanism::Rah;
pub use self::medium::{MediumError, SecurityMedium, UserKey};
pub(crate) use self::open::answer_signature;
