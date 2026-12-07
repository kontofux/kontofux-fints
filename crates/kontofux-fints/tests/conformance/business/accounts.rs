//! [Messages C.10.1.3 to C.10.1.5] SEPA-Kontoverbindung anfordern: HKSPA,
//! HISPA and HISPAS in versions 1, 2 and 3; [Messages B.3.3] `ktz`.
//!
//! The specification has no example messages for this transaction: the
//! examples are built strictly from the tables, with the synthetic values of
//! [`super::values`].

use kontofux_fints::v3::segment::business::accounts::{
    Hispa, HispaV1, HispaV2, HispaV3, Hispas, HispasV1, HispasV2, HispasV3, Hkspa, HkspaV1, HkspaV2, HkspaV3,
    SepaAccountParametersV1, SepaAccountParametersV2, SepaAccountParametersV3,
};
use kontofux_fints::v3::segment::group::{Ktv, Ktz};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::values::generated::{self, optional};
use super::values::{
    BIC, IBAN, PAIN_001, assert_value_round_trip, bank, bic, descriptor, iban, ktv, ktz, segment_row, touchdown,
};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{
    an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, decode, num,
};

/// The pain.008 schema of the examples.
const PAIN_008: &str = "urn:iso:std:iso:20022:tech:xsd:pain.008.001.08";

/// A second account of the user at the same bank.
fn other_account() -> Ktv {
    Ktv { number: an("9876543210"), ..ktv() }
}

/// An account without IBAN and BIC, such as a securities account
/// [Messages C.10.1.3]: "Kontoverwendung SEPA" = `N`.
fn non_sepa() -> Ktz {
    Ktz { sepa: false, iban: None, bic: None, number: an("9876543210"), subaccount: None, bank: bank() }
}

fn hkspa3(accounts: Vec<Ktv>) -> HkspaV3 {
    HkspaV3 { accounts, max_entries: None, touchdown: None }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkspaV1>(), "HKSPA", 1, Role::Request),  // C.10.1.3
        (segment_row::<HispaV1>(), "HISPA", 1, Role::Response), // C.10.1.3
        (segment_row::<HispasV1>(), "HISPAS", 1, Role::Parameter), // C.10.1.3
        (segment_row::<HkspaV2>(), "HKSPA", 2, Role::Request),  // C.10.1.4
        (segment_row::<HispaV2>(), "HISPA", 2, Role::Response), // C.10.1.4
        (segment_row::<HispasV2>(), "HISPAS", 2, Role::Parameter), // C.10.1.4
        (segment_row::<HkspaV3>(), "HKSPA", 3, Role::Request),  // C.10.1.5
        (segment_row::<HispaV3>(), "HISPA", 3, Role::Response), // C.10.1.5
        (segment_row::<HispasV3>(), "HISPAS", 3, Role::Parameter), // C.10.1.5
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkspa_asks_for_one_account_or_for_all() {
    // [Messages C.10.1.3] Kontoverbindung ktv O ..999: without one, the
    // bank answers for all accounts of the customer.
    let one = HkspaV1 { accounts: vec![ktv()] };
    assert_encodes(&one, 3, None, b"HKSPA:3:1+1234567890::280:12345678'");
    assert_decodes(b"HKSPA:3:1+1234567890::280:12345678'", &one);
    assert_encodes(&HkspaV1 { accounts: vec![] }, 3, None, b"HKSPA:3:1'");
    assert_decodes(b"HKSPA:3:2'", &HkspaV2 { accounts: vec![], max_entries: None, touchdown: None });
    assert_encodes(&hkspa3(vec![ktv()]), 3, None, b"HKSPA:3:3+1234567890::280:12345678'");
    assert_round_trip::<HkspaV3>(b"HKSPA:3:3+1234567890::280:12345678+9876543210::280:12345678'");
}

#[test]
fn hkspa_keeps_the_position_of_omitted_accounts() {
    // [Formals H.1.5] an omitted element keeps its position while
    // significant elements follow; [Messages C.10.1.5] Kontoverbindung
    // ..999, then Maximale Anzahl Einträge, then Aufsetzpunkt. [Formals H.1.2]
    // "Mehrfach auftretende optionale Datenstrukturen": inside a segment a
    // repeated optional element keeps all its positions ("dürfen keine
    // Auslassungen von Syntaxzeichen vorgenommen werden", "DE1+DE1++++DE2"):
    // the 999 accounts are elements 2 to 1000, Maximale Anzahl Einträge is
    // element 1001 and Aufsetzpunkt 1002, not only the positions the
    // accounts use.
    let account = "1234567890::280:12345678";
    let separators = |count: usize| "+".repeat(count);
    let cases: [(String, HkspaV3); 3] = [
        (
            format!("HKSPA:3:3{}TD0001'", separators(1001)),
            HkspaV3 { touchdown: Some(touchdown("TD0001")), ..hkspa3(vec![]) },
        ),
        (
            format!("HKSPA:3:3+{account}{}TD0001'", separators(1000)),
            HkspaV3 { touchdown: Some(touchdown("TD0001")), ..hkspa3(vec![ktv()]) },
        ),
        (
            format!("HKSPA:3:3+{account}+9876543210::280:12345678{}20'", separators(998)),
            HkspaV3 { max_entries: Some(num(20)), ..hkspa3(vec![ktv(), other_account()]) },
        ),
    ];
    for (bytes, segment) in &cases {
        assert_encodes(segment, 3, None, bytes.as_bytes());
        assert_decodes(bytes.as_bytes(), segment);
    }
}

#[test]
fn hkspa_table() {
    // [Messages C.10.1.5] Maximale Anzahl Einträge num ..4 > 0, Aufsetzpunkt
    // an ..35; [B.3.1] ktv: Konto-/Depotnummer M, Kreditinstitutskennung M.
    missing::<HkspaV3>(&[(b"HKSPA:3:3+::280:12345678'", "accounts"), (b"HKSPA:3:3+1234567890::'", "accounts")]);
    malformed::<HkspaV3>(&[(b"HKSPA:3:3+1234567890::ABC:12345678'", "accounts")]);
    // [Formals H.1.2] Maximale Anzahl Einträge is element 1001 and
    // Aufsetzpunkt element 1002, after the 999 positions of Kontoverbindung
    // (corrected from elements 3 and 4).
    let after_accounts = |rest: &str| format!("HKSPA:3:3{}{rest}'", "+".repeat(999));
    for max_entries in ["+0", "+12345", "+1O"] {
        malformed::<HkspaV3>(&[(after_accounts(max_entries).as_bytes(), "max_entries")]);
    }
    too_long::<HkspaV3>(after_accounts("++123456789012345678901234567890123456").as_bytes());
    let zero = HkspaV3 { max_entries: Some(num(0)), ..hkspa3(vec![]) };
    assert_encode_fails(&zero, EncodeError::Invalid { field: "max_entries" });
}

/// The user's giro account and a securities account.
const ACCOUNTS: &[u8] =
    b"HISPA:4:3:3+J:DE89370400440532013000:TESTDEFFXXX:1234567890::280:12345678+N:::9876543210::280:12345678'";

#[test]
fn hispa_lists_sepa_and_other_accounts() {
    // [Messages C.10.1.5] SEPA-Kontoverbindung ktz O ..999; [B.3.3] IBAN and
    // BIC only with Kontoverwendung SEPA = J.
    let expected = HispaV3 { accounts: vec![ktz(), non_sepa()] };
    assert_decodes(ACCOUNTS, &expected);
    assert_encodes(&expected, 4, Some(3), ACCOUNTS);
    assert_round_trip::<HispaV3>(ACCOUNTS);
    assert_decodes(
        b"HISPA:4:1:3+J:DE89370400440532013000:TESTDEFFXXX:1234567890::280:12345678'",
        &HispaV1 { accounts: vec![ktz()] },
    );
    assert_decodes(b"HISPA:4:2:3'", &HispaV2 { accounts: vec![] });
}

#[test]
fn hispa_ktz_table() {
    // [Messages B.3.3] Kontoverwendung SEPA jn M; IBAN and BIC M if J;
    // Konto-/Depotnummer M; Kreditinstitutskennung M.
    missing::<HispaV3>(&[
        (b"HISPA:4:3:3+J::TESTDEFFXXX:1234567890::280:12345678'", "accounts"),
        (b"HISPA:4:3:3+J:DE89370400440532013000::1234567890::280:12345678'", "accounts"),
        (b"HISPA:4:3:3+J:DE89370400440532013000:TESTDEFFXXX:::280:12345678'", "accounts"),
        (b"HISPA:4:3:3+:DE89370400440532013000:TESTDEFFXXX:1234567890::280:12345678'", "accounts"),
    ]);
    malformed::<HispaV3>(&[
        (b"HISPA:4:3:3+X:DE89370400440532013000:TESTDEFFXXX:1234567890::280:12345678'", "accounts"),
        (b"HISPA:4:3:3+J:DE00370400440532013000:TESTDEFFXXX:1234567890::280:12345678'", "accounts"),
    ]);
}

#[test]
fn ktz_iban_and_bic_follow_the_sepa_flag_when_writing() {
    // [Messages B.3.3] IBAN, BIC: "M: wenn Kontoverwendung SEPA = J,
    // leer: sonst".
    let without_iban = Ktz { iban: None, ..ktz() };
    assert_encode_fails(&HispaV3 { accounts: vec![without_iban] }, EncodeError::Missing { field: "accounts" });
    let without_bic = Ktz { bic: None, ..ktz() };
    assert_encode_fails(&HispaV3 { accounts: vec![without_bic] }, EncodeError::Missing { field: "accounts" });
    let not_sepa = Ktz { iban: Some(iban(IBAN)), bic: Some(bic(BIC)), ..non_sepa() };
    assert_encode_fails(&HispaV3 { accounts: vec![not_sepa] }, EncodeError::NotAllowed { field: "accounts" });
}

#[test]
fn hispas_names_the_options_and_the_pain_formats() {
    // [Messages D "Parameter SEPA-Kontoverbindung anfordern"] versions 1, 2
    // and 3; [Messages D "Unterstützte SEPA-Datenformate"] URNs, `:` escaped
    // [Formals H.1.3].
    let v1 = b"HISPAS:30:1:4+1+1+0+J:N:N:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09'";
    let v2 = b"HISPAS:30:2:4+1+1+0+J:N:N:J:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09'";
    let v3 = hispas3().parameters;
    let parameters = SepaAccountParametersV1 {
        single_accounts: v3.single_accounts,
        national_accounts: v3.national_accounts,
        structured_purpose: v3.structured_purpose,
        formats: vec![descriptor(PAIN_001)],
    };
    let v1_expected =
        HispasV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    assert_decodes(v1, &v1_expected);
    assert_round_trip::<HispasV1>(v1);
    let parameters = SepaAccountParametersV2 {
        single_accounts: v3.single_accounts,
        national_accounts: v3.national_accounts,
        structured_purpose: v3.structured_purpose,
        max_entries_allowed: v3.max_entries_allowed,
        formats: vec![descriptor(PAIN_001)],
    };
    let v2_expected =
        HispasV2 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    assert_decodes(v2, &v2_expected);
    assert_round_trip::<HispasV2>(v2);
}

/// HISPAS version 3 with two pain formats and no reserved positions.
const HISPAS_3: &[u8] = b"HISPAS:30:3:4+1+1+0+J:N:N:J:0:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09:\
urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.008.001.08'";

fn hispas3() -> HispasV3 {
    HispasV3 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: SepaAccountParametersV3 {
            single_accounts: true,
            national_accounts: false,
            structured_purpose: false,
            max_entries_allowed: true,
            reserved_purpose_len: num(0),
            formats: vec![descriptor(PAIN_001), descriptor(PAIN_008)],
        },
    }
}

#[test]
fn hispas_version_3_reserves_purpose_positions() {
    // [Messages C.10.1.5] Parameter SEPA-Kontoverbindung anfordern version 3;
    // [Messages D "Anzahl reservierter Verwendungszweckstellen"] num ..2.
    assert_decodes(HISPAS_3, &hispas3());
    assert_encodes(&hispas3(), 30, Some(4), HISPAS_3);
    let without_formats = b"HISPAS:30:3:4+1+1+0+J:N:N:J:35'";
    let decoded = decode::<HispasV3>(without_formats).unwrap().segment;
    assert_eq!((decoded.parameters.reserved_purpose_len, decoded.parameters.formats.len()), (num(35), 0));
}

#[test]
fn hispas_table() {
    // [Formals D.6] the three elements of every parameter segment;
    // [Messages D] the flags jn M, reserved positions num ..2 M and at most
    // 35, SEPA descriptors an ..256 O ..99.
    missing::<HispasV3>(&[
        (b"HISPAS:30:3:4+1+1+0'", "parameters"),
        (b"HISPAS:30:3:4+1+1+0+J:N:N:J'", "parameters"),
        (b"HISPAS:30:3:4++1+0+J:N:N:J:0'", "max_orders"),
    ]);
    let hundred = format!("HISPAS:30:1:4+1+1+0+J:N:N:{}'", vec!["u"; 100].join(":"));
    malformed::<HispasV3>(&[
        (b"HISPAS:30:3:4+1+1+0+J:N:X:J:0'", "parameters"),
        (b"HISPAS:30:3:4+1+1+0+J:N:N:J:36'", "parameters"),
        (b"HISPAS:30:3:4+1+4+0+J:N:N:J:0'", "min_signatures"),
        (b"HISPAS:30:3:4+1+1+5+J:N:N:J:0'", "security_class"),
    ]);
    malformed::<HispasV1>(&[(hundred.as_bytes(), "parameters")]);
    let ninety_nine = format!("HISPAS:30:1:4+1+1+0+J:N:N:{}'", vec!["u"; 99].join(":"));
    assert_eq!(decode::<HispasV1>(ninety_nine.as_bytes()).unwrap().segment.parameters.formats.len(), 99);
    too_long::<HispasV1>(&[b"HISPAS:30:1:4+1+1+0+J:N:N:".as_slice(), &[b'u'; 257], b"'"].concat());
}

fn generated_ktz(generator: &mut Generator) -> Ktz {
    let sepa = generator.one_in(2);
    Ktz {
        sepa,
        iban: sepa.then(|| iban(IBAN)),
        bic: sepa.then(|| bic(BIC)),
        number: generated::an(generator),
        subaccount: optional(generator, generated::an),
        bank: generated::kik(generator),
    }
}

fn generated_parameters(generator: &mut Generator) -> SepaAccountParametersV3 {
    SepaAccountParametersV3 {
        single_accounts: generator.one_in(2),
        national_accounts: generator.one_in(2),
        structured_purpose: generator.one_in(2),
        max_entries_allowed: generator.one_in(2),
        reserved_purpose_len: num(generator.below(36) as u64),
        formats: (0..generator.below(4)).map(|_| descriptor(&generated::text(generator, 256))).collect(),
    }
}

#[test]
fn generated_segments_round_trip() {
    // [ARCHITECTURE §17] decode(encode(x)) == x for HKSPA, HISPA and HISPAS.
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkspaV3 {
            accounts: (0..generator.below(4)).map(|_| generated::ktv(generator)).collect(),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        let response = HispaV3 { accounts: (0..generator.below(4)).map(|_| generated_ktz(generator)).collect() };
        assert_value_round_trip(&response, seed);
        let parameters = HispasV3 { parameters: generated_parameters(generator), ..hispas3() };
        assert_value_round_trip(&parameters, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [ARCHITECTURE §5.1] one variant per implemented version.
    assert_eq!((Hkspa::ID, Hkspa::IMPLEMENTED), (HkspaV3::ID, [1, 2, 3].as_slice()));
    assert_eq!((Hispa::ID, Hispa::IMPLEMENTED), (HispaV3::ID, [1, 2, 3].as_slice()));
    assert_eq!((Hispas::ID, Hispas::IMPLEMENTED), (HispasV3::ID, [1, 2, 3].as_slice()));
}
