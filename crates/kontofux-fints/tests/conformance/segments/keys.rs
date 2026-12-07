//! [HBCI B.6.1] The key-management segments, version 3 each: HKISA, HIISA,
//! HKSAK, HKSSP, HISSP, with the data element groups of [HBCI D].

use kontofux_fints::types::DialogId;
use kontofux_fints::v3::segment::element::{Bin, Num};
use kontofux_fints::v3::segment::security::{
    AlgorithmCode, HiisaV3, HisspV3, HkisaV3, HksakV3, HksspV3, KeyFunction, KeyKind, KeyMessageRelation, KeyName,
    Profile, PublicKeyGroup, PublicKeyUsage, RevocationReason, SecurityMethodCode, SecurityTimestamp, TimestampKind,
};

use super::missing;
use crate::support::fixture::now;
use crate::support::segments::{
    assert_decodes, assert_encodes, assert_round_trip, decode, decode_tolerant, kik, num, user,
};

fn code(value: u16) -> AlgorithmCode {
    AlgorithmCode::new(value).unwrap()
}

fn rah_10() -> Profile {
    Profile { method: SecurityMethodCode::Rah, version: num(10) }
}

fn key(holder: &str, kind: KeyKind, number: u64, version: u64) -> KeyName {
    KeyName { bank: kik("12345678"), user: user(holder), kind, number: num(number), version: num(version) }
}

/// A synthetic 4-byte modulus and the exponent 65537, as in the
/// placeholders of the [Formals G] examples.
fn public_key(usage: PublicKeyUsage, mode: u16) -> PublicKeyGroup {
    PublicKeyGroup {
        usage,
        mode: code(mode),
        algorithm: code(10),
        modulus: Bin::new(b"\xC1\x02\x03\x04".to_vec()).unwrap(),
        modulus_kind: code(12),
        exponent: Bin::new(vec![0x01, 0x00, 0x01]).unwrap(),
        exponent_kind: code(13),
    }
}

/// `…+6:19:10:@4@<modulus>:12:@3@<exponent>:13` for a PSS signing key.
const SIGNING_KEY: &[u8] = b"6:19:10:@4@\xC1\x02\x03\x04:12:@3@\x01\x00\x01:13";

#[test]
fn hkisa_asks_for_the_banks_key_by_name() {
    // [HBCI B.6.1.2] 2 (expects an answer), 124 (Certificate Status
    // Request), profile, key name; 999 while no key is known.
    let segment = HkisaV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::StatusRequest,
        profile: rah_10(),
        key: key("999", KeyKind::Signing, 999, 999),
        certificate: None,
    };
    assert_encodes(&segment, 4, None, b"HKISA:4:3+2+124+RAH:10+280:12345678:999:S:999:999'");
    assert_round_trip::<HkisaV3>(b"HKISA:5:3+2+124+RAH:10+280:12345678:bankkeys:V:1:1'");
}

#[test]
fn hiisa_delivers_a_key_with_its_name() {
    // [HBCI B.6.1.3] 1 (answer), the dialog id and message number of the
    // request, 224 (Certificate Status Notice), key name, public key.
    let bytes = [b"HIISA:5:3:4+1+0+1+224+280:12345678:bankkeys:S:1:1+".as_slice(), SIGNING_KEY, b"'"].concat();
    let expected = HiisaV3 {
        relation: KeyMessageRelation::Answer,
        exchange_reference: DialogId::new("0").unwrap(),
        message_reference: Num::new(1).unwrap(),
        function: KeyFunction::StatusNotice,
        key: key("bankkeys", KeyKind::Signing, 1, 1),
        public_key: public_key(PublicKeyUsage::Signing, 19),
        certificate: None,
    };
    assert_decodes(&bytes, &expected);
    assert_round_trip::<HiisaV3>(&bytes);
}

#[test]
fn the_formals_example_of_hiisa_decodes() {
    // [Formals G "Übermittlung eines öffentlichen Schlüssels"] (RDH era:
    // a D key, mode 17), with synthetic modulus and exponent.
    let bytes = [
        b"HIISA:8:3:8+1+4711+1+224+280:10020030:12345:D:1:1+6:17:10:@12@".as_slice(),
        b"MODULUSBYTES:12:@3@\x01\x00\x01:13'",
    ]
    .concat();
    let decoded = decode::<HiisaV3>(&bytes).unwrap().segment;
    assert_eq!(decoded.key.kind, KeyKind::DigitalSignature);
    assert_eq!(decoded.public_key.mode, code(17));
    assert_eq!(decoded.public_key.modulus.as_bytes(), b"MODULUSBYTES");
}

#[test]
fn hksak_submits_a_public_key_of_the_user() {
    // [HBCI B.6.1.1] 2, 112 (Certificate Replacement), profile, the new
    // key's name, the key; an encryption key of RAH-10 with mode 2 [B.1.5].
    let segment = HksakV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::Replacement,
        profile: rah_10(),
        key: key("testuser", KeyKind::Encryption, 1, 2),
        public_key: public_key(PublicKeyUsage::Encryption, 2),
        certificate: None,
    };
    let expected =
        [b"HKSAK:3:3+2+112+RAH:10+280:12345678:testuser:V:1:2+5:2:10:@4@\xC1\x02\x03\x04:12:@3@\x01\x00\x01:13'"
            .as_slice()]
        .concat();
    assert_encodes(&segment, 3, None, &expected);
    assert_round_trip::<HksakV3>(&expected);
}

#[test]
fn the_formals_example_of_hksak_lacks_the_profile_of_version_3() {
    // [Formals G "Schlüsseländerung"] shows `HKSAK:8:3+2+112+<key name>+…`
    // without the Sicherheitsprofil that [HBCI B.6.1.1] puts at position 4
    // of version 3: the security document's table governs, and the example
    // is refused (the key name does not fit the profile's place).
    let bytes = [b"HKSAK:8:3+2+112+280:10020030:12345:S:1:1+".as_slice(), SIGNING_KEY, b"'"].concat();
    assert!(decode::<HksakV3>(&bytes).is_err());
}

#[test]
fn hkssp_locks_by_the_signing_key_with_a_reason() {
    // [HBCI B.6.1.4] 2, 130 (Certificate Revocation), profile, the signing
    // key, Sperrenkennzeichen 1/501/999, optionally from when (kind 6, CRT).
    let segment = HksspV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::Revocation,
        profile: rah_10(),
        key: key("testuser", KeyKind::Signing, 1, 1),
        reason: RevocationReason::Compromised,
        timestamp: Some(SecurityTimestamp {
            kind: TimestampKind::CertificateRevocation,
            date: Some(now().date()),
            time: Some(now().time()),
        }),
        certificate: None,
    };
    assert_encodes(&segment, 3, None, b"HKSSP:3:3+2+130+RAH:10+280:12345678:testuser:S:1:1+1+6:20261204:120000'");
    assert_round_trip::<HksspV3>(b"HKSSP:3:3+2+130+RAH:10+280:12345678:999:S:999:999+999'");
}

#[test]
fn hissp_confirms_a_lock() {
    // [HBCI B.6.1.5] 1, dialog id and message number of the lock, 231
    // (Revocation Confirmation), the locked signing key, the reason, the
    // time ("M" in the table).
    let bytes = b"HISSP:4:3:3+1+DIALOG0002+2+231+280:12345678:testuser:S:1:1+501+6:20261204:120000'";
    let decoded = decode::<HisspV3>(bytes).unwrap().segment;
    assert_eq!(decoded.reason, RevocationReason::SuspectedCompromise);
    assert_eq!(decoded.function, KeyFunction::RevocationConfirmation);
    assert_round_trip::<HisspV3>(bytes);
}

#[test]
fn mandatory_elements_of_the_key_segments() {
    // [HBCI B.6.1.3, B.6.1.5] status M.
    missing::<HiisaV3>(&[(b"HIISA:5:3:4+1+0+1+224+280:12345678:bankkeys:S:1:1'", "public_key")]);
    missing::<HisspV3>(&[(b"HISSP:4:3:3+1+DIALOG0002+2+231+280:12345678:testuser:S:1:1+501'", "timestamp")]);
}

#[test]
fn the_code_lists_of_key_management() {
    // [HBCI D] Bezeichner für Funktionstyp, Sperrenkennzeichen,
    // Verwendungszweck für öffentlichen Schlüssel.
    let functions = [
        (KeyFunction::Replacement, "112"),
        (KeyFunction::StatusRequest, "124"),
        (KeyFunction::Revocation, "130"),
        (KeyFunction::StatusNotice, "224"),
        (KeyFunction::RevocationConfirmation, "231"),
    ];
    for (function, wire) in functions {
        let segment = HkisaV3 {
            relation: KeyMessageRelation::ExpectsAnswer,
            function,
            profile: rah_10(),
            key: key("999", KeyKind::Signing, 999, 999),
            certificate: None,
        };
        let expected = format!("HKISA:3:3+2+{wire}+RAH:10+280:12345678:999:S:999:999'");
        assert_encodes(&segment, 3, None, expected.as_bytes());
    }
    let reasons = [(RevocationReason::Compromised, "1"), (RevocationReason::SuspectedCompromise, "501")];
    for (reason, wire) in reasons.into_iter().chain([(RevocationReason::OtherReasons, "999")]) {
        let bytes = format!("HKSSP:3:3+2+130+RAH:10+280:12345678:testuser:S:1:1+{wire}'");
        assert_eq!(decode::<HksspV3>(bytes.as_bytes()).unwrap().segment.reason, reason);
    }
}

#[test]
fn a_lock_confirmation_without_its_timestamp_is_read_tolerantly() {
    // [HBCI B.6.1.5] the table makes "Sicherheitsdatum und -uhrzeit"
    // mandatory, its rule says "Enthält optional Datum und Uhrzeit": refused
    // in Strict mode (mandatory_elements_of_the_key_segments), read with a
    // deviation otherwise [ARCHITECTURE §14.1].
    let bytes = b"HISSP:4:3:3+1+DIALOG0002+2+231+280:12345678:testuser:S:1:1+501'";
    let (decoded, deviations) = decode_tolerant::<HisspV3>(bytes);
    assert_eq!(decoded.unwrap().segment.timestamp, None);
    let kinds: Vec<_> = deviations.iter().map(|deviation| deviation.kind()).collect();
    assert_eq!(kinds, [kontofux_fints::compat::DeviationKind::MissingMandatory]);
}
