//! [HBCI B.2.2.1 Abbildung 1] The data of a RAH-10 message: ZKA padding
//! (`80`, then `00` up to a multiple of the AES block length 16, always at
//! least the `80`), AES-256 in CBC mode with the initialisation vector 0.

use kontofux_fints::rah::{CryptoError, Cryptography, SessionKey};

use crate::support::{crypto, hex};

fn session_key() -> SessionKey {
    SessionKey::from_bytes(hex(vector!("session.key.hex")).try_into().unwrap())
}

/// (plaintext, ciphertext) of the vectors: 1, 15, 16 and 33 bytes, so one
/// block, a block filled to the last byte by the `80`, a whole padding
/// block, and several blocks.
fn cases() -> [(&'static [u8], &'static [u8]); 4] {
    [
        (vector!("aes.1.plain.hex"), vector!("aes.1.cipher.hex")),
        (vector!("aes.15.plain.hex"), vector!("aes.15.cipher.hex")),
        (vector!("aes.16.plain.hex"), vector!("aes.16.cipher.hex")),
        (vector!("aes.33.plain.hex"), vector!("aes.33.cipher.hex")),
    ]
}

#[test]
fn encryption_is_the_one_openssl_computed() {
    for (plain, cipher) in cases() {
        assert_eq!(crypto().encrypt(&session_key(), &hex(plain)).unwrap(), hex(cipher), "{} bytes", hex(plain).len());
    }
}

#[test]
fn decryption_removes_the_zka_padding() {
    for (plain, cipher) in cases() {
        assert_eq!(*crypto().decrypt(&session_key(), &hex(cipher)).unwrap(), hex(plain));
    }
}

#[test]
fn a_length_that_is_not_whole_blocks_fails() {
    let cipher = hex(vector!("aes.33.cipher.hex"));
    assert_eq!(crypto().decrypt(&session_key(), &cipher[..47]).map(|_| ()), Err(CryptoError::Failed));
    assert_eq!(crypto().decrypt(&session_key(), &[]).map(|_| ()), Err(CryptoError::Failed));
}

#[test]
fn a_padding_that_is_not_the_zka_padding_fails_without_detail() {
    // [HBCI B.2.2] a padding error says nothing but that it failed: a last
    // block without the `80` marker (here: 16 bytes encrypted as they are,
    // as a bank using another padding would) is refused like any other.
    let other_key = SessionKey::from_bytes([0x11; 32]);
    let cipher = hex(vector!("aes.16.cipher.hex"));
    assert_eq!(crypto().decrypt(&other_key, &cipher).map(|_| ()), Err(CryptoError::Failed));
}

#[test]
fn a_last_block_that_is_not_the_zka_padding_fails() {
    // [HBCI B.2.2.1] "M || '80' || '00' || … || '00'": a last block without
    // the `80` (16 zero bytes), and one with a byte after the `80` that is
    // not `00`, decrypt to something that is not the ZKA padding; [B.2.2]
    // both fail alike, without detail.
    for name in [vector!("aes.no-marker.cipher.hex"), vector!("aes.not-zero.cipher.hex")] {
        assert_eq!(crypto().decrypt(&session_key(), &hex(name)).map(|_| ()), Err(CryptoError::Failed));
    }
}

#[test]
fn every_length_round_trips() {
    let key = session_key();
    for length in 0..=48 {
        let plain: Vec<u8> = (0..length).map(|value| value as u8).collect();
        let cipher = crypto().encrypt(&key, &plain).unwrap();
        assert_eq!(cipher.len(), (length / 16 + 1) * 16, "always padded, to whole blocks");
        assert_eq!(*crypto().decrypt(&key, &cipher).unwrap(), plain);
    }
}
