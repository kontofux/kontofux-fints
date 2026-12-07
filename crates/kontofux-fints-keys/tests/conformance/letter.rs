//! [HBCI B.3.1.1.2] The hash value of a public key for the INI letter:
//! SHA-256 over the exponent, padded with leading zero bytes to the length
//! of the modulus, followed by the modulus.

use kontofux_fints::rah::{KeyHash, PublicKey};

use crate::support::{crypto, hex, public};

/// The modulus of the example key of [HBCI B.3.1.1.2, Abbildung 5].
const EXAMPLE_MODULUS: &str = "\
    97A9D8FD6846BA8C5EDBE0F51C3541413C4AB37C956ACC1129E3A763A67BA86D\
    E81D99D274246E6CC6FDA99CA2191544BF2A5DB6935BFAFB8819FEB21C96FB4F\
    5E666A2DF8805E849B428CE69A76AB525A36C16D81D1650ABC863586E78E5BB5\
    EFE084A1447669DE34D531A2D0250278B5BEABC0D930B10491DF0D3BE1333DE7\
    2457CDE5A213EF954B23815891608571393E00927CF9063A973D3F875280AF4E\
    3739F19E14A57130336CE4DD3866E8B2296BBFF225363E0FA055394A317A6988\
    9BD626B6B653CAC7404A607929C497DC433B54A6B64433E0E80517435013EED4\
    F2EFF2BDB22AB9875295FC56932475A7E7D1CD909AD3D878991DC3214D2F5AA3";

#[test]
fn the_example_of_the_specification() {
    // [HBCI B.3.1.1.2, Abbildung 5] exponent 65537 shown padded to 256
    // bytes, a 2048-bit modulus, and the printed hash value.
    let key = PublicKey::new(&hex(EXAMPLE_MODULUS.as_bytes()), &[0x01, 0x00, 0x01]).unwrap();
    let expected = KeyHash::parse(
        "BF C2 A1 01 7C 65 31 9C 8B 1B D8 26 09 85 E6 1F A9 99 1A 65 17 BF 67 86 17 D8 7C EE DC C3 61 11",
    )
    .unwrap();
    assert_eq!(key.hash(crypto().as_ref()).unwrap(), expected);
}

#[test]
fn the_synthetic_keys_hash_as_openssl_computed() {
    let cases = [
        (vector!("bank-signing.modulus.hex"), vector!("bank-signing.ini-hash.hex")),
        (vector!("bank-encryption.modulus.hex"), vector!("bank-encryption.ini-hash.hex")),
        (vector!("user-signing.modulus.hex"), vector!("user-signing.ini-hash.hex")),
    ];
    for (modulus, hash) in cases {
        let expected = KeyHash::from_bytes(hex(hash).try_into().unwrap());
        assert_eq!(public(modulus).hash(crypto().as_ref()).unwrap(), expected);
    }
}
