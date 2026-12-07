//! The PIN/TAN security segments of the golden exchanges, as values:
//! the filler values of [PINTAN B.9] and the fixed clock of
//! [`super::fixture`].

use kontofux_fints::types::{Pin, Tan, TanMethodId};
use kontofux_fints::v3::segment::element::{An, Bin};
use kontofux_fints::v3::segment::security::{
    AlgorithmCode, Compression, EncryptionAlgorithm, HashAlgorithm, HnshaV2, HnshkV4, HnvskV3, KeyKind, KeyName,
    Profile, SecurityArea, SecurityFunction, SecurityIdentification, SecurityMethodCode, SecurityParty, SecurityRole,
    SecurityTimestamp, SignatureAlgorithm, TimestampKind, UserSignature,
};

use super::fixture::{BANK_CODE, PIN, USER, now};
use super::segments::{an, kik, num, system, user};

fn code(value: u16) -> AlgorithmCode {
    AlgorithmCode::new(value).unwrap()
}

/// `PIN:1` (one-step) or `PIN:2` (two-step) [PINTAN B.9.1].
pub fn profile(version: u64) -> Profile {
    Profile { method: SecurityMethodCode::Pin, version: num(version) }
}

/// `1::<system id>` [PINTAN B.9.3].
pub fn identification(system_id: &str) -> SecurityIdentification {
    SecurityIdentification { party: SecurityParty::Sender, cid: None, party_id: Some(system(system_id)) }
}

/// `1:20261204:120000`.
pub fn timestamp() -> SecurityTimestamp {
    SecurityTimestamp { kind: TimestampKind::Security, date: Some(now().date()), time: Some(now().time()) }
}

/// `280:12345678:testuser:<kind>:0:0` [PINTAN B.9.2].
pub fn key(kind: KeyKind) -> KeyName {
    KeyName { bank: kik(BANK_CODE), user: user(USER), kind, number: num(0), version: num(0) }
}

/// The encryption head of the golden exchanges [PINTAN B.9.8, B.9.9].
pub fn hnvsk(version: u64, system_id: &str) -> HnvskV3 {
    HnvskV3 {
        profile: profile(version),
        function: SecurityFunction::Cleartext,
        role: SecurityRole::Issuer,
        identification: identification(system_id),
        timestamp: timestamp(),
        encryption: EncryptionAlgorithm {
            usage: code(2),
            mode: code(2),
            algorithm: code(13),
            key: Bin::new(vec![0; 8]).unwrap(),
            key_kind: code(5),
            iv_kind: code(1),
            iv: None,
        },
        key: key(KeyKind::Encryption),
        compression: Compression::None,
        certificate: None,
    }
}

/// The signature head of the golden exchanges [PINTAN B.9.4 to B.9.6].
pub fn hnshk(version: u64, function: u16, reference: &str, system_id: &str) -> HnshkV4 {
    HnshkV4 {
        profile: profile(version),
        function: SecurityFunction::PinTan(TanMethodId::new(function).unwrap()),
        control_reference: an(reference),
        area: SecurityArea::HeadAndData,
        role: SecurityRole::Issuer,
        identification: identification(system_id),
        reference_number: num(1),
        timestamp: timestamp(),
        hash: HashAlgorithm { usage: code(1), algorithm: code(999), parameter_kind: code(1), parameter: None },
        signature: SignatureAlgorithm { usage: code(6), algorithm: code(10), mode: code(16) },
        key: key(KeyKind::Signing),
        certificate: None,
    }
}

/// The signature tail with the PIN and, if given, a TAN [PINTAN B.9.7].
pub fn hnsha(reference: &str, tan: Option<&str>) -> HnshaV2 {
    HnshaV2 {
        control_reference: An::new(reference).unwrap(),
        validation: None,
        user_signature: Some(UserSignature {
            pin: Pin::new(PIN.to_owned()),
            tan: tan.map(|tan| Tan::new(tan.to_owned())),
        }),
    }
}
