//! RAH-10 key files for the `kontofux-fints` client library: the user's
//! software keys, the cryptography of RAH-10, and a passphrase-protected
//! file to keep them in (FinTS 3.0, Security HBCI B.1.5, B.2.3).
//!
//! The core `kontofux-fints` speaks the protocol of RAH-10 and holds no
//! cryptography (docs/ARCHITECTURE.md §6.1). This crate supplies it:
//!
//! | You want | Use |
//! |---|---|
//! | the primitives (SHA-256, PSS verification, zero-padded RSA, AES-256-CBC with ZKA padding) | [`SoftwareCryptography`], an implementation of [`Cryptography`] |
//! | an RSA key pair held in memory | [`SoftwareKey`], an implementation of [`PrivateKey`] |
//! | the user's medium on disk: create it, unlock it, write it back | [`KeyFile`], [`UnlockedKeyFile`] |
//!
//! **Unstable:** not covered by semver (`kontofux-fints` docs/API.md §2.3):
//! RAH-10 has not met a real bank yet. This crate builds on the core's
//! feature `unstable-rah` (enabled by this crate), and an application that
//! uses it accepts breaking changes in any release until it becomes stable.
//!
//! # First-time setup with a key file
//!
//! ```text
//! 1. access.fetch_bank_keys()                → FetchedBankKeys (not trusted)
//! 2. fetched.verify(&letter_hash, &crypto)   → VerifiedBankKeys: the user compared the bank's INI letter
//! 3. KeyFile::create(owner, verified, &passphrase, params)
//!                                            → UnlockedKeyFile: new key pairs, sized like the bank's key
//! 4. save unlocked.to_bytes()                (atomically: "The key file on disk")
//! 5. access.submit_keys(&unlocked.credentials())
//! 6. print unlocked.ini_letter(now) and send it to the bank, signed by hand
//! 7. access.synchronize(&credentials) once the bank activated the keys
//! 8. save again whenever unlocked.revision() changed (every dialog: the signature counter)
//! ```
//!
//! # Cryptography
//!
//! RAH-10 needs (HBCI B.1.5, B.2): RSA up to 4096 bits with RSASSA-PSS
//! (MGF1-SHA-256, salt 32) over a double SHA-256 hash, **raw** RSA for the
//! session key ("Pad=Zero", HBCI B.2.2.1 Abbildung 3), AES-256 in CBC mode
//! with a zero IV and the ZKA padding. Every bank answer is opened by
//! decrypting its session key with the user's private key.
//!
//! The implementation is RustCrypto's: `rsa` 0.10 (constant-time
//! arithmetic on `crypto-bigint`; the timing side channel RUSTSEC-2023-0071
//! "Marvin" of earlier releases is fixed from 0.10.0, which matters because
//! RAH decrypts with the private key on every answer; raw RSA through its
//! `hazmat` module), `sha2`, `aes` with `cbc` (no padding mode: the ZKA
//! padding is this crate's, removed in constant time), and for the file
//! `argon2` (Argon2id) and `chacha20poly1305` (XChaCha20-Poly1305).
//! `aws-lc-rs`, already in the family's graph through the HTTPS transport,
//! was the first choice and is not usable: it offers RSA encryption only
//! with OAEP or PKCS#1 v1.5 padding, and reaching the raw operation would
//! take `unsafe` calls into `aws-lc-sys`, which the family forbids.
//!
//! # Randomness
//!
//! Only the PSS salt of a signature comes from the caller's entropy
//! (`kontofux_fints::env::Entropy`, a cryptographically secure generator by
//! its contract), so that a test dialog with a deterministic source replays
//! byte for byte; a fixed salt does not weaken PSS.
//!
//! Every secret comes from the operating system, whatever source the
//! caller has: new key pairs ([`SoftwareKey::generate`],
//! [`KeyFile::create`], [`UnlockedKeyFile::begin_key_change`]: a long-term
//! key from a deterministic source could be recomputed by anybody), the
//! session key of every message
//! ([`SoftwareCryptography`]'s `new_session_key`), and what protects the
//! key file: its salt and every nonce. The file
//! is encrypted with XChaCha20-Poly1305 under a key derived from the
//! passphrase and the salt; one key and nonce used twice would leak the
//! keystream and Poly1305's key, and with them the means to forge a file
//! that swaps the bank keys the user trusts. A deterministic source (as in
//! tests, or a broken one) must not be able to cause that. The blinding of
//! the private-key operations, which changes no output, draws from the
//! operating system as well.
//!
//! # Side channels and secrets in memory
//!
//! - **RSA.** `rsa` 0.10 computes with constant-time arithmetic
//!   (`crypto-bigint`), and every private-key operation (signing, opening a
//!   session key) is additionally blinded with fresh randomness. Opening a
//!   session key checks that all but its last 32 bytes are zero with a
//!   constant-time comparison (`subtle`) over the whole block, and fails
//!   with one generic error whatever was wrong (HBCI B.2.2: "außer dem
//!   negativen Prüfergebnis selbst keine weiteren Details"); only that final
//!   outcome is branched on.
//! - **ZKA padding.** After AES-256-CBC decryption the padding is checked
//!   in constant time over the whole last block (no early exit, the marker
//!   position chosen with `subtle`), and every failure, including a length
//!   that is not whole blocks, is the same error. RAH-10 has no message
//!   authentication over the ciphertext (only the signature inside it, and
//!   not every bank signs), so the padding check must not become an oracle.
//! - **Signatures** are checked by `rsa`'s RSASSA-PSS verification, which
//!   handles public data only.
//! - **Zeroization.** Private keys (`rsa::PrivateKey` erases itself),
//!   session keys ([`SessionKey`](kontofux_fints::rah::SessionKey)),
//!   decrypted message data and session-key blocks, the passphrase, the key
//!   derived from it (and Argon2's working memory), PKCS#8 encodings and the
//!   plaintext of the key file are erased when dropped (`zeroize`). The key
//!   file's plaintext is encrypted and decrypted in place, and its buffer
//!   grows by explicit copies that erase the old allocation, so no copy of a
//!   private key is left behind in freed memory by this crate. `Debug`
//!   prints sizes and key names, never key material, passphrases or the
//!   owner's identity.
//!
//! # The key file
//!
//! Format version 1, all integers big-endian:
//!
//! ```text
//! "KFXK" | version 1 | kdf 1 (Argon2id 1.3) | m_cost u32 (KiB) | t_cost u32 | p_cost u32
//!        | salt length u8 | salt (16..=64) | aead 1 (XChaCha20-Poly1305) | nonce (24)
//!        | ciphertext with tag
//! ```
//!
//! The key is Argon2id of the passphrase (RFC 9106) with the parameters of
//! the header; everything before the ciphertext is the associated data, so
//! a changed header fails like a wrong passphrase. The plaintext is a
//! sequence of tagged, length-prefixed sections (tag u8, length u32): the
//! owner (bank code, user id), the profile `RAH:10`, each user key pair
//! (role, number, version, current or staged, PKCS#8), each bank key (role,
//! number, version, holder, modulus, exponent), the next signature id, the
//! lock. Reading is bounded (1 MiB, parameters within [`KdfParams`]'
//! limits, so a file cannot make the reader spend unbounded memory or time,
//! nor talk it down to weak parameters), and every secret is erased from
//! memory when dropped.
//!
//! The application owns the file, like the access state: this crate reads
//! and writes bytes only.
//!
//! # The key file on disk
//!
//! The key file is the one thing whose loss is expensive: after a key
//! change the bank accepts only the new keys, and a torn or lost file means
//! a lock and a new INI letter by post. Write it **atomically, durably and
//! readable by its owner only**, never with a plain `fs::write`:
//! `kontofux-fints-store-fs` has the functions for it
//! (`write_private_atomic`: temporary file with mode `0600`, `fsync`,
//! rename, `fsync` of the directory; `read_bounded` with
//! [`KeyFile::MAX_LEN`]; `create_private_directory`). Write it after
//! [`KeyFile::create`], before a key change is sent, and whenever
//! [`UnlockedKeyFile::revision`] changed (after every dialog: the signature
//! counter).
//!
//! The passphrase is hashed as given, without Unicode normalisation
//! ([`Passphrase`]); an empty one is refused.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

mod crypto;
mod file;
mod key;
mod rng;
mod session;
mod signature;
mod zka;

pub use self::crypto::SoftwareCryptography;
pub use self::file::{KdfParams, KeyFile, KeyFileError, Passphrase, UnlockedKeyFile};
pub use self::key::{KeyError, SoftwareKey};

pub use kontofux_fints::rah::{Cryptography, PrivateKey};

/// Not part of the API: the entry points of the fuzz targets (`fuzz/` in
/// the repository). They may change or go away in any release.
#[doc(hidden)]
pub mod fuzzing {
    pub use crate::file::fuzzing::{decode_content, plaintext};
}
