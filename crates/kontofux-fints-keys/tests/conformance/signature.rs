//! [HBCI B.1.5, B.2.1.2] Signatures of RAH-10: RSASSA-PSS with MGF1 and
//! SHA-256, salt length 32, over the SHA-256 hash of the signed data
//! ("SHA-256 / SHA-256", HBCI D "Hashalgorithmus, kodiert" value 6).

use kontofux_fints::rah::{CryptoError, Cryptography, PrivateKey};

use crate::support::{Constant, crypto, hex, key, public};

#[test]
fn a_signature_made_by_openssl_verifies() {
    // The vector: openssl's PSS over SHA-256(signed.bin), so PSS hashes
    // that hash again (README).
    let key = public(vector!("user-signing.modulus.hex"));
    let signature = hex(vector!("signed.pss.hex"));
    assert_eq!(crypto().verify(&key, vector!("signed.bin"), &signature), Ok(()));
}

#[test]
fn our_signature_with_a_given_salt_is_the_known_answer() {
    // PSS is randomised by its salt only: with the salt 32 × 07 from the
    // entropy, the signature is the one Python and OpenSSL computed (README,
    // `signed.pss-salt07.hex`). A round trip through our own `verify` could
    // not tell a wrong hashing or encoding from a right one; this can.
    let signer = key(vector!("user-signing.p8.der"));
    let signature = signer.sign(vector!("signed.bin"), &mut Constant(7)).unwrap();
    assert_eq!(signature, hex(vector!("signed.pss-salt07.hex")));
}

#[test]
fn a_signature_over_the_data_hashed_once_does_not_verify() {
    // [HBCI B.1.5; D "Hashalgorithmus, kodiert"] RAH-10's signing key uses
    // code 6 "SHA-256 / SHA-256", not code 3 "SHA-256": a signature over the
    // single hash is not a RAH-10 signature.
    let key = public(vector!("user-signing.modulus.hex"));
    let signature = hex(vector!("signed.pss-single.hex"));
    assert_eq!(crypto().verify(&key, vector!("signed.bin"), &signature), Err(CryptoError::Failed));
}

#[test]
fn a_changed_signature_does_not_verify() {
    let key = public(vector!("user-signing.modulus.hex"));
    let mut signature = hex(vector!("signed.pss.hex"));
    signature[100] ^= 0x01;
    assert_eq!(crypto().verify(&key, vector!("signed.bin"), &signature), Err(CryptoError::Failed));
}

#[test]
fn changed_data_does_not_verify() {
    let key = public(vector!("user-signing.modulus.hex"));
    let signature = hex(vector!("signed.pss.hex"));
    let mut signed = vector!("signed.bin").to_vec();
    signed[0] = b'X';
    assert_eq!(crypto().verify(&key, &signed, &signature), Err(CryptoError::Failed));
}

#[test]
fn another_key_does_not_verify() {
    let key = public(vector!("bank-signing.modulus.hex"));
    let signature = hex(vector!("signed.pss.hex"));
    assert_eq!(crypto().verify(&key, vector!("signed.bin"), &signature), Err(CryptoError::Failed));
}

#[test]
fn a_signature_of_the_wrong_length_does_not_verify() {
    // [HBCI D "Validierungsresultat"] as long as the modulus.
    let key = public(vector!("user-signing.modulus.hex"));
    let signature = hex(vector!("signed.pss.hex"));
    assert_eq!(crypto().verify(&key, vector!("signed.bin"), &signature[1..]), Err(CryptoError::Failed));
}

#[test]
fn a_signature_of_ours_verifies_with_the_public_key_and_has_the_modulus_length() {
    let signer = key(vector!("user-signing.p8.der"));
    let signature = signer.sign(b"HNSHK:2:4+RAH:10+2+1'", &mut Constant(7)).unwrap();
    assert_eq!(signature.len(), 256);
    assert_eq!(crypto().verify(signer.public_key(), b"HNSHK:2:4+RAH:10+2+1'", &signature), Ok(()));
}

#[test]
fn the_salt_comes_from_the_entropy_so_signatures_replay() {
    // PSS is randomised by its salt; with the salt from the caller's
    // entropy a recorded dialog is reproduced byte for byte
    // (kontofux_fints::rah, "Entropy").
    let signer = key(vector!("user-signing.p8.der"));
    let first = signer.sign(b"data", &mut Constant(7)).unwrap();
    assert_eq!(signer.sign(b"data", &mut Constant(7)).unwrap(), first);
    assert_ne!(signer.sign(b"data", &mut Constant(8)).unwrap(), first);
}

#[test]
fn signing_fails_without_entropy() {
    let signer = key(vector!("user-signing.p8.der"));
    let failed = signer.sign(b"data", &mut kontofux_fints_testkit::env::FailingEntropy);
    assert!(matches!(failed, Err(CryptoError::Entropy(_))), "{failed:?}");
}
