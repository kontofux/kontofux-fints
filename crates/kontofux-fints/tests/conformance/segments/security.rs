//! [HBCI B.5.1] HNSHK, [B.5.2] HNSHA, [B.5.3] HNVSK, [B.5.4] HNVSD, as used
//! by PIN/TAN [PINTAN B.9].

use kontofux_fints::types::{Date, TanMethodId, Time};
use kontofux_fints::v3::segment::element::{Bin, Bytes};
use kontofux_fints::v3::segment::security::{
    AlgorithmCode, Compression, EncryptionAlgorithm, HashAlgorithm, HnshaV2, HnshkV4, HnvsdV1, HnvskV3, KeyKind,
    KeyName, Profile, SecurityArea, SecurityFunction, SecurityIdentification, SecurityMethodCode, SecurityParty,
    SecurityRole, SecurityTimestamp, SignatureAlgorithm, TimestampKind,
};

use super::{malformed, missing};
use crate::support::envelope::{hnsha, hnshk, hnvsk};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, decode, kik, num, system, user};

fn code(value: u16) -> AlgorithmCode {
    AlgorithmCode::new(value).unwrap()
}

fn spec_key(kind: KeyKind) -> KeyName {
    KeyName { bank: kik("10020030"), user: user("12345"), kind, number: num(0), version: num(0) }
}

fn spec_identification() -> SecurityIdentification {
    SecurityIdentification { party: SecurityParty::Sender, cid: None, party_id: Some(system("2")) }
}

const HNSHK: &[u8] = b"HNSHK:2:4+PIN:1+999+654321+1+1+1::2+3234+1:20020701:111144+1:999:1+6:10:16+\
280:10020030:12345:S:0:0'";

#[test]
fn hnshk_example_of_pin_tan_decodes() {
    // [PINTAN F.2.2] Signaturkopf, one-step method 999 [PINTAN B.9.1, B.9.4].
    let expected = HnshkV4 {
        profile: Profile { method: SecurityMethodCode::Pin, version: num(1) },
        function: SecurityFunction::PinTan(TanMethodId::ONE_STEP),
        control_reference: an("654321"),
        area: SecurityArea::HeadAndData,
        role: SecurityRole::Issuer,
        identification: spec_identification(),
        reference_number: num(3234),
        timestamp: SecurityTimestamp {
            kind: TimestampKind::Security,
            date: Some(Date::new(2002, 7, 1).unwrap()),
            time: Some(Time::new(11, 11, 44).unwrap()),
        },
        hash: HashAlgorithm { usage: code(1), algorithm: code(999), parameter_kind: code(1), parameter: None },
        signature: SignatureAlgorithm { usage: code(6), algorithm: code(10), mode: code(16) },
        key: spec_key(KeyKind::Signing),
        certificate: None,
    };
    assert_decodes(HNSHK, &expected);
    assert_round_trip::<HnshkV4>(HNSHK);
}

#[test]
fn hnshk_of_a_two_step_dialog() {
    // [PINTAN B.9.1] "2" for a two-step dialog, [B.9.4] the method's number.
    assert_encodes(
        &hnshk(2, 912, "66052", "SYSID0001"),
        2,
        None,
        b"HNSHK:2:4+PIN:2+912+66052+1+1+1::SYSID0001+1+1:20261204:120000+1:999:1+6:10:16+\
280:12345678:testuser:S:0:0'",
    );
}

#[test]
fn hnshk_table() {
    // [HBCI B.5.1] elements 2 to 12 M; Bereich 1, Rolle 1, 3, 4.
    missing::<HnshkV4>(&[
        (b"HNSHK:2:4++999+1+1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "profile"),
        (b"HNSHK:2:4+PIN:1++1+1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "function"),
        (b"HNSHK:2:4+PIN:1+999++1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "control_reference"),
        (b"HNSHK:2:4+PIN:1+999+1+1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16'", "key"),
    ]);
    malformed::<HnshkV4>(&[
        (b"HNSHK:2:4+PIN:1+3+1+1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "function"),
        (b"HNSHK:2:4+PIN:1+999+1+3+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "area"),
        (b"HNSHK:2:4+PIN:1+999+1+1+2+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "role"),
        (b"HNSHK:2:4+XYZ:1+999+1+1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:S:0:0'", "profile"),
        (b"HNSHK:2:4+PIN:1+999+1+1+1+1::2+1+1:20020701:111144+1:999:1+6:10:16+280:1:1:X:0:0'", "key"),
    ]);
}

#[test]
fn hnsha_carries_pin_and_tan() {
    // [Formals H.2.2] Signaturabschluss PIN/TAN "HNSHA:8:2+654321++83427:954378'";
    // [PINTAN B.9.7] Validierungsresultat empty, PIN and TAN in the
    // Benutzerdefinierte Signatur.
    let bytes = b"HNSHA:8:2+654321++83427:954378'";
    let decoded = decode::<HnshaV2>(bytes).unwrap().segment;
    assert_eq!(decoded.control_reference, an("654321"));
    assert!(decoded.validation.is_none());
    assert!(decoded.user_signature.as_ref().is_some_and(|signature| signature.tan.is_some()));
    assert_round_trip::<HnshaV2>(bytes);
}

#[test]
fn hnsha_without_tan() {
    // [PINTAN F.2.2] "HNSHA:5:2+654321++83427'"
    let decoded = decode::<HnshaV2>(b"HNSHA:5:2+654321++83427'").unwrap().segment;
    assert!(decoded.user_signature.as_ref().is_some_and(|signature| signature.tan.is_none()));
    assert_encodes(&hnsha("66052", None), 6, None, b"HNSHA:6:2+66052++12345'");
    assert_encodes(&hnsha("67438088", Some("123456")), 4, None, b"HNSHA:4:2+67438088++12345:123456'");
}

#[test]
fn hnsha_never_prints_the_secrets() {
    // [ARCHITECTURE §15.1] PIN and TAN are secret.
    let debug = format!("{:?}", hnsha("66052", Some("987654")));
    assert!(!debug.contains("12345") && !debug.contains("987654"), "{debug}");
    missing::<HnshaV2>(&[(b"HNSHA:5:2+++83427'", "control_reference")]);
}

const HNVSK: &[u8] = b"HNVSK:998:3+PIN:1+998+1+1::2+1:20020610:102044+2:2:13:@8@\x00\x00\x00\x00\x00\x00\x00\x00:5:1+\
280:10020030:12345:V:0:0+0'";

#[test]
fn hnvsk_example_of_pin_tan_decodes() {
    // [PINTAN F.2.2] Verschlüsselungskopf with the fillers of [B.9.8, B.9.9].
    let expected = HnvskV3 {
        profile: Profile { method: SecurityMethodCode::Pin, version: num(1) },
        function: SecurityFunction::Cleartext,
        role: SecurityRole::Issuer,
        identification: spec_identification(),
        timestamp: SecurityTimestamp {
            kind: TimestampKind::Security,
            date: Some(Date::new(2002, 6, 10).unwrap()),
            time: Some(Time::new(10, 20, 44).unwrap()),
        },
        encryption: EncryptionAlgorithm {
            usage: code(2),
            mode: code(2),
            algorithm: code(13),
            key: Bin::new(vec![0; 8]).unwrap(),
            key_kind: code(5),
            iv_kind: code(1),
            iv: None,
        },
        key: spec_key(KeyKind::Encryption),
        compression: Compression::None,
        certificate: None,
    };
    assert_decodes(HNVSK, &expected);
    assert_round_trip::<HnvskV3>(HNVSK);
}

#[test]
fn hnvsk_of_the_golden_exchanges() {
    // [PINTAN B.9.8] 998, [B.9.9] the filler key of eight zero bytes.
    assert_encodes(
        &hnvsk(2, "SYSID0001"),
        998,
        None,
        b"HNVSK:998:3+PIN:2+998+1+1::SYSID0001+1:20261204:120000+2:2:13:@8@\x00\x00\x00\x00\x00\x00\x00\x00:5:1+\
280:12345678:testuser:V:0:0+0'",
    );
    missing::<HnvskV3>(&[(
        b"HNVSK:998:3+PIN:1+998+1+1::2+1:20020610:102044+2:2:13:@1@\x00:5:1+280:1:1:V:0:0'",
        "compression",
    )]);
}

#[test]
fn hnvsd_holds_binary_data() {
    // [HBCI B.5.4] Daten, verschlüsselt bin; [PINTAN B.9.10] the segments in
    // clear text.
    let bytes = b"HNVSD:999:1+@15@HKEND:3:1+4711''";
    let expected = HnvsdV1 { data: Bytes::new(b"HKEND:3:1+4711'".to_vec()).unwrap() };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HnvsdV1>(bytes);
    malformed::<HnvsdV1>(&[(b"HNVSD:999:1+HKEND'", "data")]);
    missing::<HnvsdV1>(&[(b"HNVSD:999:1'", "data")]);
}
