//! [HBCI B.3.1.1 "Schlüsselgenerierung bei RAH"] Key pairs: exponent 65537,
//! a modulus without leading zero bits, at most 4096 bits.

use kontofux_fints::rah::PrivateKey;
use kontofux_fints_keys::{KeyError, SoftwareKey};

use crate::support::{hex, key};

#[test]
fn a_pkcs8_key_reads_with_its_public_half() {
    let key = key(vector!("user-signing.p8.der"));
    assert_eq!(key.public_key().modulus(), hex(vector!("user-signing.modulus.hex")));
    assert_eq!(key.public_key().exponent(), [0x01, 0x00, 0x01]);
}

#[test]
fn bytes_that_are_not_a_key_are_refused() {
    assert_eq!(SoftwareKey::from_pkcs8_der(b"not a key").map(|_| ()), Err(KeyError::Encoding));
    assert_eq!(SoftwareKey::from_pkcs8_der(vector!("user-signing.spki.der")).map(|_| ()), Err(KeyError::Encoding));
}

#[test]
fn a_key_writes_and_reads_back() {
    let key = key(vector!("user-encryption.p8.der"));
    let der = key.to_pkcs8_der().unwrap();
    assert_eq!(SoftwareKey::from_pkcs8_der(&der).unwrap().public_key(), key.public_key());
}

#[test]
fn a_generated_key_has_the_size_asked_for_and_the_exponent_65537() {
    // [HBCI B.3.1.1] e = 2^16 + 1; 2^(N-1) <= n < 2^N.
    let key = SoftwareKey::generate(2048).unwrap();
    assert_eq!(key.public_key().bits(), 2048);
    assert_eq!(key.public_key().exponent(), [0x01, 0x00, 0x01]);
}

#[test]
fn sizes_outside_rah_10_are_refused() {
    // [HBCI B.1.2] at most 4096 bits; at least 2048 by policy.
    for bits in [1024, 2047, 4104] {
        assert_eq!(SoftwareKey::generate(bits).map(|_| ()), Err(KeyError::Size { bits }), "{bits}");
    }
}

#[test]
fn every_generated_key_is_new() {
    // A long-term key takes the operating system's randomness
    // unconditionally; no caller-supplied (possibly deterministic) source
    // can make two keys equal.
    let (first, second) = (SoftwareKey::generate(2048).unwrap(), SoftwareKey::generate(2048).unwrap());
    assert_ne!(first.public_key(), second.public_key());
}

#[test]
fn the_private_key_is_never_printed() {
    let key = key(vector!("user-signing.p8.der"));
    assert_eq!(format!("{key:?}"), "SoftwareKey { bits: 2048 }");
}
