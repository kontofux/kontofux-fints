//! [Messages C.9.1] Freistellung von Zinserträgen: the list (HKFRD, HIFRD,
//! HIFRDS), versions 2 to 4, and submitting (HKFRA, HIFRA, HIFRAS),
//! changing (HKFRN, HIFRNS) and deleting (HKFRL, HIFRLS) an order, version 1.

use kontofux_fints::compat::{Conformance, DeviationKind, Deviations};
use kontofux_fints::v3::segment::business::exemption::{
    ExemptionKindCode, ExemptionListParametersV1, ExemptionListParametersV2, Hifra, HifraV1, Hifras, HifrasV1, Hifrd,
    HifrdV2, HifrdV3, HifrdV4, Hifrds, HifrdsV2, HifrdsV3, HifrdsV4, Hifrls, HifrlsV1, Hifrns, HifrnsV1, Hkfra,
    HkfraV1, Hkfrd, HkfrdV2, HkfrdV3, HkfrdV4, Hkfrl, HkfrlV1, Hkfrn, HkfrnV1, Institution, MaritalStatusCode,
};
use kontofux_fints::v3::segment::element::An;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{DecodeCx, EncodeError, Family, Role, Segment, codec};

use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, bank, date, eur, ktv, segment_row, touchdown};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, num};

const BANK: &str = "280:12345678";

fn an<const N: usize>(text: &str) -> An<N> {
    An::new(text).unwrap()
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkfrdV2>(), "HKFRD", 2, Role::Request),
        (segment_row::<HkfrdV3>(), "HKFRD", 3, Role::Request),
        (segment_row::<HkfrdV4>(), "HKFRD", 4, Role::Request),
        (segment_row::<HifrdV2>(), "HIFRD", 2, Role::Response),
        (segment_row::<HifrdV3>(), "HIFRD", 3, Role::Response),
        (segment_row::<HifrdV4>(), "HIFRD", 4, Role::Response),
        (segment_row::<HifrdsV2>(), "HIFRDS", 2, Role::Parameter),
        (segment_row::<HifrdsV3>(), "HIFRDS", 3, Role::Parameter),
        (segment_row::<HifrdsV4>(), "HIFRDS", 4, Role::Parameter),
        (segment_row::<HkfraV1>(), "HKFRA", 1, Role::Request),
        (segment_row::<HifraV1>(), "HIFRA", 1, Role::Response),
        (segment_row::<HifrasV1>(), "HIFRAS", 1, Role::Parameter),
        (segment_row::<HkfrnV1>(), "HKFRN", 1, Role::Request),
        (segment_row::<HifrnsV1>(), "HIFRNS", 1, Role::Parameter),
        (segment_row::<HkfrlV1>(), "HKFRL", 1, Role::Request),
        (segment_row::<HifrlsV1>(), "HIFRLS", 1, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkfrd_names_years_and_only_version_4_continues() {
    // [Messages C.9.1.1.1, C.9.1.1.2] kik O, id, Jahr num 4 O up to 9.
    let all = HkfrdV2 { bank: None, account_number: None, years: Vec::new() };
    assert_encodes(&all, 3, None, b"HKFRD:3:2'");
    assert_decodes(b"HKFRD:3:2'", &all);
    let years = HkfrdV3 { bank: Some(bank()), account_number: None, years: vec![num(2026), num(2027)] };
    let wire = format!("HKFRD:3:3+{BANK}++2026+2027'");
    assert_encodes(&years, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &years);
    // [Messages C.9.1.1.3] nine positions for the years, then the
    // Aufsetzpunkt.
    let next = HkfrdV4 {
        bank: None,
        institution: Some(num(1)),
        all_institutions: Some(true),
        account_number: None,
        max_entries: None,
        years: vec![num(2026)],
        touchdown: Some(touchdown("TD0001")),
    };
    assert_encodes(&next, 3, None, b"HKFRD:3:4++1+J+++2026+++++++++TD0001'");
    assert_decodes(b"HKFRD:3:4++1+J+++2026+++++++++TD0001'", &next);
    malformed::<HkfrdV4>(&[(b"HKFRD:3:4+++++0'", "max_entries")]);
    let ten = HkfrdV2 { years: vec![num(2026); 10], ..all };
    assert_encode_fails(&ten, EncodeError::Invalid { field: "years" });
}

#[test]
fn hifrd_describes_the_order_of_one_period() {
    // [Messages C.9.1.1.1] the accounts are those the order applies to.
    let second = HifrdV2 {
        bank: Some(bank()),
        valid_from: date(2026, 1, 1),
        valid_to: Some(date(2026, 12, 31)),
        amount: eur(801, 0),
        remaining: Some(eur(6755, 1)),
        submitted: None,
        accounts: vec![ktv()],
    };
    let wire = format!("HIFRD:4:2:3+{BANK}+20260101+20261231+801,:EUR+675,5:EUR++1234567890::{BANK}'");
    assert_encodes(&second, 4, Some(3), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &second);

    // [Messages C.9.1.1.2] an open end, marital status, used amount, id.
    let third = HifrdV3 {
        bank: None,
        valid_from: date(2026, 1, 1),
        valid_to: None,
        amount: eur(801, 0),
        marital_status: Some(MaritalStatusCode::Widowed),
        remaining: None,
        used: Some(eur(1255, 1)),
        submitted: Some(date(2025, 12, 15)),
        order_id: Some(an("FSA-0001")),
        accounts: Vec::new(),
    };
    let wire = b"HIFRD:4:3:3++20260101++801,:EUR+6++125,5:EUR+20251215+FSA-0001'";
    assert_encodes(&third, 4, Some(3), wire);
    assert_decodes(wire, &third);

    // [Messages C.9.1.1.3] a certificate has no amount.
    let certificate = HifrdV4 {
        bank: None,
        institution: Some(num(2)),
        kind: ExemptionKindCode::Certificate,
        valid_from: date(2025, 1, 1),
        valid_to: Some(date(2027, 12, 31)),
        amount: None,
        marital_status: None,
        remaining: None,
        used: None,
        tax_office_number: Some(an("NV-4711")),
        submitted: None,
        order_id: None,
        accounts: Vec::new(),
    };
    let wire = b"HIFRD:4:4:3++2+N+20250101+20271231+++++NV-4711'";
    assert_encodes(&certificate, 4, Some(3), wire);
    assert_decodes(wire, &certificate);
    missing::<HifrdV4>(&[(b"HIFRD:4:4:3++++20250101'", "kind"), (b"HIFRD:4:4:3+++F'", "valid_from")]);
    missing::<HifrdV3>(&[(b"HIFRD:4:3:3++20260101'", "amount")]);
}

#[test]
fn an_order_of_version_2_without_an_end_is_read() {
    // "Gültig bis" is mandatory in version 2 only: an order until revoked
    // is still one.
    let mut deviations = Deviations::new();
    let cx = &mut DecodeCx::new(Conformance::Tolerant, &mut deviations);
    let read = codec::from_bytes::<HifrdV2>(b"HIFRD:4:2:3++20260101++801,:EUR'", cx).unwrap().segment;
    assert_eq!(read.valid_to, None);
    assert!(deviations.as_slice().iter().any(|seen| seen.kind() == DeviationKind::MissingMandatory));
}

#[test]
fn hkfra_needs_the_partner_for_a_joint_order_and_for_no_other() {
    // [Messages C.9.1.2] Einverständnis des Partners: M if the marital
    // status is 2, N otherwise.
    let single = HkfraV1 {
        bank: Some(bank()),
        valid_from: date(2027, 1, 1),
        valid_to: None,
        amount: eur(1000, 0),
        marital_status: MaritalStatusCode::Single,
        partner_consent: None,
    };
    let wire = format!("HKFRA:3:1+{BANK}+20270101++1000,:EUR+1'");
    assert_encodes(&single, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &single);
    let joint = HkfraV1 {
        valid_to: Some(date(2027, 12, 31)),
        marital_status: MaritalStatusCode::MarriedJointly,
        partner_consent: Some(true),
        ..single.clone()
    };
    let wire = format!("HKFRA:3:1+{BANK}+20270101+20271231+1000,:EUR+2+J'");
    assert_encodes(&joint, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &joint);

    let silent = HkfraV1 { partner_consent: None, ..joint };
    assert_encode_fails(&silent, EncodeError::Missing { field: "partner_consent" });
    let needless = HkfraV1 { partner_consent: Some(true), ..single };
    assert_encode_fails(&needless, EncodeError::NotAllowed { field: "partner_consent" });

    let answer = HifraV1 { order_id: Some(an("FSA-0002")), amount: Some(eur(1000, 0)), accounts: vec![ktv()] };
    let wire = format!("HIFRA:4:1:3+FSA-0002+1000,:EUR+1234567890::{BANK}'");
    assert_encodes(&answer, 4, Some(3), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &answer);
    assert_decodes(b"HIFRA:4:1:3'", &HifraV1 { order_id: None, amount: None, accounts: Vec::new() });
}

#[test]
fn hkfrn_and_hkfrl_name_the_order_by_its_id() {
    // [Messages C.9.1.3] Gültig ab: M if there is no Gültig bis.
    let change = HkfrnV1 {
        bank: bank(),
        valid_from: Some(date(2026, 1, 1)),
        valid_to: None,
        amount: Some(eur(500, 0)),
        submitted: None,
        marital_status: MaritalStatusCode::Divorced,
        partner_consent: None,
        order_id: an("FSA-0001"),
    };
    let wire = format!("HKFRN:3:1+{BANK}+20260101++500,:EUR++4++FSA-0001'");
    assert_encodes(&change, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &change);
    let undated = HkfrnV1 { valid_from: None, ..change.clone() };
    assert_encode_fails(&undated, EncodeError::Missing { field: "valid_from" });
    let silent = HkfrnV1 { marital_status: MaritalStatusCode::MarriedJointly, ..change };
    assert_encode_fails(&silent, EncodeError::Missing { field: "partner_consent" });

    // [Messages C.9.1.4]
    let delete = HkfrlV1 {
        bank: bank(),
        valid_from: date(2026, 1, 1),
        valid_to: None,
        amount: Some(eur(801, 0)),
        submitted: Some(date(2025, 12, 15)),
        marital_status: MaritalStatusCode::MarriedJointly,
        partner_consent: Some(true),
        order_id: an("FSA-0001"),
    };
    let wire = format!("HKFRL:3:1+{BANK}+20260101++801,:EUR+20251215+2+J+FSA-0001'");
    assert_encodes(&delete, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &delete);
    missing::<HkfrlV1>(&[
        (format!("HKFRL:3:1+{BANK}+20260101++++1'").as_bytes(), "order_id"),
        (format!("HKFRL:3:1+{BANK}+++++1++FSA-0001'").as_bytes(), "valid_from"),
        (format!("HKFRL:3:1+{BANK}+20260101+++++FSA-0001'").as_bytes(), "marital_status"),
    ]);
}

#[test]
fn the_parameters_of_the_four_transactions() {
    // [Messages D] "Parameter Freistellungsdaten", versions 1 and 2; the
    // others have none.
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    assert_decodes(b"HIFRDS:7:2:3+1+1+0'", &HifrdsV2 { max_orders, min_signatures, security_class });
    let parameters = ExemptionListParametersV1 { account_allowed: true };
    let third = HifrdsV3 { max_orders, min_signatures, security_class, parameters };
    assert_encodes(&third, 7, Some(3), b"HIFRDS:7:3:3+1+1+0+J'");
    assert_decodes(b"HIFRDS:7:3:3+1+1+0+J'", &third);
    let institution = |id, name| Institution { id: num(id), name: an(name) };
    let parameters = ExemptionListParametersV2 {
        account_allowed: false,
        all_institutions_allowed: true,
        max_entries_allowed: false,
        institutions: vec![institution(1, "Musterbank"), institution(2, "Musterfonds")],
    };
    let fourth = HifrdsV4 { max_orders, min_signatures, security_class, parameters };
    assert_encodes(&fourth, 7, Some(3), b"HIFRDS:7:4:3+1+1+0+N:J:N:1:Musterbank:2:Musterfonds'");
    assert_decodes(b"HIFRDS:7:4:3+1+1+0+N:J:N:1:Musterbank:2:Musterfonds'", &fourth);
    assert_decodes(b"HIFRAS:7:1:3+1+1+0'", &HifrasV1 { max_orders, min_signatures, security_class });
    assert_decodes(b"HIFRNS:7:1:3+1+1+0'", &HifrnsV1 { max_orders, min_signatures, security_class });
    assert_decodes(b"HIFRLS:7:1:3+1+1+0'", &HifrlsV1 { max_orders, min_signatures, security_class });
}

#[test]
fn a_trace_never_shows_the_users_tax_data() {
    let order = HkfrlV1 {
        bank: bank(),
        valid_from: date(2026, 4, 17),
        valid_to: Some(date(2027, 5, 19)),
        amount: Some(eur(80177, 2)),
        submitted: Some(date(2025, 6, 21)),
        marital_status: MaritalStatusCode::MarriedJointly,
        partner_consent: Some(true),
        order_id: an("FSA-0001"),
    };
    let listed = HifrdV4 {
        bank: None,
        institution: None,
        kind: ExemptionKindCode::Certificate,
        valid_from: date(2026, 4, 17),
        valid_to: Some(date(2027, 5, 19)),
        amount: Some(eur(80177, 2)),
        marital_status: Some(MaritalStatusCode::Widowed),
        remaining: Some(eur(80177, 2)),
        used: Some(eur(80177, 2)),
        tax_office_number: Some(an("NV-4711")),
        submitted: Some(date(2025, 6, 21)),
        order_id: Some(an("FSA-0001")),
        accounts: vec![ktv()],
    };
    for shown in [format!("{order:?}"), format!("{listed:?}")] {
        let hidden =
            ["80177", "801", "Married", "Widowed", "Certificate", "4711", "FSA-0001", "1234567890", "17", "19", "21"];
        for content in hidden {
            assert!(!shown.contains(content), "{content}: {shown}");
        }
    }
}

#[test]
fn generated_segments_round_trip() {
    let status =
        |generator: &mut Generator| *generator.pick(&[MaritalStatusCode::Single, MaritalStatusCode::Separated]);
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let listed = HifrdV4 {
            bank: optional(generator, generated::kik),
            institution: optional(generator, |_| num(7)),
            kind: ExemptionKindCode::Order,
            valid_from: generated::day(generator),
            valid_to: optional(generator, generated::day),
            amount: Some(eur(801, 0)),
            marital_status: optional(generator, status),
            remaining: optional(generator, |_| eur(1, 2)),
            used: optional(generator, |_| eur(801, 0)),
            tax_office_number: optional(generator, generated::an),
            submitted: optional(generator, generated::day),
            order_id: optional(generator, generated::an),
            accounts: (0..generator.below(4)).map(|_| generated::ktv(generator)).collect(),
        };
        assert_value_round_trip(&listed, seed);
        let change = HkfrnV1 {
            bank: generated::kik(generator),
            valid_from: Some(generated::day(generator)),
            valid_to: optional(generator, generated::day),
            amount: optional(generator, |_| eur(5, 1)),
            submitted: optional(generator, generated::day),
            marital_status: status(generator),
            partner_consent: None,
            order_id: generated::an(generator),
        };
        assert_value_round_trip(&change, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1]
    let (list, one) = ([2, 3, 4].as_slice(), [1].as_slice());
    assert_eq!((Hkfrd::ID, Hkfrd::IMPLEMENTED), (HkfrdV2::ID, list));
    assert_eq!((Hifrd::ID, Hifrd::IMPLEMENTED), (HifrdV2::ID, list));
    assert_eq!((Hifrds::ID, Hifrds::IMPLEMENTED), (HifrdsV2::ID, list));
    assert_eq!((Hkfra::ID, Hkfra::IMPLEMENTED), (HkfraV1::ID, one));
    assert_eq!((Hifra::ID, Hifra::IMPLEMENTED), (HifraV1::ID, one));
    assert_eq!((Hifras::ID, Hifras::IMPLEMENTED), (HifrasV1::ID, one));
    assert_eq!((Hkfrn::ID, Hkfrn::IMPLEMENTED), (HkfrnV1::ID, one));
    assert_eq!((Hifrns::ID, Hifrns::IMPLEMENTED), (HifrnsV1::ID, one));
    assert_eq!((Hkfrl::ID, Hkfrl::IMPLEMENTED), (HkfrlV1::ID, one));
    assert_eq!((Hifrls::ID, Hifrls::IMPLEMENTED), (HifrlsV1::ID, one));
}
