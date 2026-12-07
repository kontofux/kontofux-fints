//! Known-answer tests of the RAH-10 cryptography against the specification
//! and against vectors made independently with OpenSSL
//! (`tests/vectors/rah/README.md`).
//!
//! | Module | Source | Subject |
//! |---|---|---|
//! | [`letter`] | [HBCI B.3.1.1.2] | the hash value of a public key for the INI letter |
//! | [`signature`] | [HBCI B.1.5, B.2.1] | RSASSA-PSS over SHA-256/SHA-256 |
//! | [`session_key`] | [HBCI B.2.2.1, C.1.3.2.5] | the session key, zero-padded, raw RSA |
//! | [`data`] | [HBCI B.2.2.1] | AES-256-CBC with IV 0 and ZKA padding |
//! | [`keys`] | [HBCI B.3.1.1] | key pairs: reading, generating, sizes |

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

/// The bytes of a vector file under `tests/vectors/rah/`.
macro_rules! vector {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/rah/", $name)).as_slice()
    };
}

mod data;
mod keys;
mod letter;
mod session_key;
mod signature;
mod support;
