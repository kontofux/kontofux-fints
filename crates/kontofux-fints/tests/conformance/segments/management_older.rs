//! [PINTAN E.2] the first versions of three TAN-medium management
//! segments, which Sparkassen still offer instead of the current ones:
//! TAN-Generator / TAN-Liste an- bzw. ummelden (HKTAU, HITAUS 1,
//! E.2.2.1), Mobilfunkverbindung freischalten (HKMTF, HIMTFS 1,
//! E.2.3.2.1), Deaktivieren / Löschen von TAN-Medien (HKTML, HITMLS 1,
//! E.2.3.4.1).
//!
//! The examples are built from the tables (the archive shows none).

use kontofux_fints::types::{Tan, TanMediumName};
use kontofux_fints::v3::segment::element::SecretAn;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::pintan::{
    ActivationParametersV1, HimtfsV1, HitausV1, HitmlsV1, HkmtfV1, HktauV1, HktmlV1, MediumRemoval, TanMediumClass,
};
use kontofux_fints::v3::segment::{EncodeError, Role, Segment};

use super::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, decode, num};

fn medium(name: &str) -> TanMediumName {
    TanMediumName::new(name).unwrap()
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (HktauV1::ID, HktauV1::VERSION, HktauV1::ROLE, "HKTAU", 1, Role::Request),
        (HitausV1::ID, HitausV1::VERSION, HitausV1::ROLE, "HITAUS", 1, Role::Parameter),
        (HkmtfV1::ID, HkmtfV1::VERSION, HkmtfV1::ROLE, "HKMTF", 1, Role::Request),
        (HimtfsV1::ID, HimtfsV1::VERSION, HimtfsV1::ROLE, "HIMTFS", 1, Role::Parameter),
        (HktmlV1::ID, HktmlV1::VERSION, HktmlV1::ROLE, "HKTML", 1, Role::Request),
        (HitmlsV1::ID, HitmlsV1::VERSION, HitmlsV1::ROLE, "HITMLS", 1, Role::Parameter),
    ];
    for (id, version, role, expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

fn hktau() -> HktauV1 {
    HktauV1 {
        class: TanMediumClass::Generator,
        card_number: Some(an("5312345678")),
        card_sequence: Some(an("1")),
        list_number: None,
        atc: Some(num(12345)),
        tan: Some(Tan::new("987654".to_owned())),
    }
}

#[test]
fn hktau_1_activates_a_card_with_atc_and_tan() {
    // [PINTAN E.2.2.1 a)] TAN-Generator/-Liste G; Kartennummer,
    // Kartenfolgenummer, TAN-Listennummer, ATC, TAN: six elements after
    // the head, no card kind, account or validity.
    let bytes = b"HKTAU:3:1+G+5312345678+1++12345+987654'";
    assert_encodes(&hktau(), 3, None, bytes);
    let decoded = decode::<HktauV1>(bytes).unwrap().segment;
    assert_eq!(decoded.card_number, Some(an("5312345678")));
    assert_eq!(decoded.atc, Some(num(12345)));
    assert!(decoded.tan.as_ref().is_some_and(|tan| tan.matches("987654")));
    assert!(!format!("{decoded:?}").contains("987654"));
}

#[test]
fn hktau_1_names_a_tan_list_by_its_number_only() {
    // [PINTAN E.2.2.1 a)] TAN-Listennummer "M/O: DE TAN-Generator/-Liste =
    // L", the card's elements "N: sonst".
    let list = HktauV1 {
        class: TanMediumClass::List,
        card_number: None,
        card_sequence: None,
        list_number: Some(an("L-01")),
        atc: None,
        tan: None,
    };
    assert_encodes(&list, 3, None, b"HKTAU:3:1+L+++L-01'");
    let with_card = HktauV1 { card_number: Some(an("5312345678")), ..list };
    assert_encode_fails(&with_card, EncodeError::NotAllowed { field: "card_number" });
}

#[test]
fn hktau_1_knows_generator_and_list_only() {
    // [PINTAN E.2.2.1 a)] TAN-Generator/-Liste "G, L"; Kartennummer "M: DE
    // TAN-Generator/-Liste = G".
    assert_encode_fails(&HktauV1 { class: TanMediumClass::Mobile, ..hktau() }, EncodeError::Invalid { field: "class" });
    assert_encode_fails(&HktauV1 { card_number: None, ..hktau() }, EncodeError::Missing { field: "card_number" });
    malformed::<HktauV1>(&[(b"HKTAU:3:1+M'", "class")]);
}

#[test]
fn hitaus_1_has_the_three_inputs_of_the_first_parameter_group() {
    // [PINTAN E.2.2.1 c), D "Parameter TAN-Generator an- bzw. ummelden
    // #1"]: the frame of Formals D.6 and three `jn` (the archive omits the
    // table; see the module documentation of the segment).
    let parameters = HitausV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ActivationParametersV1 {
            list_number_input: false,
            card_sequence_input: true,
            atc_and_tan_required: true,
        },
    };
    let bytes = b"HITAUS:33:1:4+1+1+0+N:J:J'";
    assert_decodes(bytes, &parameters);
    assert_encodes(&parameters, 33, Some(4), bytes);
    missing::<HitausV1>(&[(b"HITAUS:33:1:4+1+1+0+N:J'", "parameters")]);
}

#[test]
fn hkmtf_1_activates_with_name_and_code_and_never_shows_the_code() {
    // [PINTAN E.2.3.2.1 a)] Bezeichnung des TAN-Mediums `an ..32`,
    // Freischaltcode `an ..8` (element version 1); no medium class.
    let request = HkmtfV1 { name: medium("Mein Handy"), activation_code: SecretAn::new("ACT-4711").unwrap() };
    assert_encodes(&request, 3, None, b"HKMTF:3:1+Mein Handy+ACT-4711'");
    assert_decodes(b"HKMTF:3:1+Mein Handy+ACT-4711'", &request);
    assert!(!format!("{request:?}").contains("ACT-4711"));
    missing::<HkmtfV1>(&[(b"HKMTF:3:1+Mein Handy'", "activation_code")]);
}

#[test]
fn hkmtf_1_refuses_a_code_beyond_eight_characters() {
    // [PINTAN E.2.3.2.1 a)] Freischaltcode `an ..8`.
    assert!(SecretAn::<8>::new("ACT-47110").is_err());
}

#[test]
fn hktml_1_deactivates_or_deletes_a_medium_of_class_l_g_or_m() {
    // [PINTAN E.2.3.4.1 a)] TAN-Medium-Klasse "L, G, M"; the name "M: DE
    // TAN-Medium-Klasse = M", the list number "= L"; N otherwise.
    let phone = HktmlV1 {
        class: TanMediumClass::Mobile,
        list_number: None,
        name: Some(medium("Mein Handy")),
        removal: MediumRemoval::Delete,
    };
    assert_encodes(&phone, 3, None, b"HKTML:3:1+M++Mein Handy+L'");
    assert_decodes(b"HKTML:3:1+M++Mein Handy+L'", &phone);
    let bilateral = HktmlV1 { class: TanMediumClass::Bilateral, ..phone.clone() };
    assert_encode_fails(&bilateral, EncodeError::Invalid { field: "class" });
    let named_generator = HktmlV1 { class: TanMediumClass::Generator, ..phone };
    assert_encode_fails(&named_generator, EncodeError::NotAllowed { field: "name" });
    missing::<HktmlV1>(&[(b"HKTML:3:1+L+++D'", "list_number")]);
}

#[test]
fn the_parameter_segments_of_hkmtf_and_hktml_1_have_no_parameters_of_their_own() {
    // [PINTAN E.2.3.2.1 c), E.2.3.4.1 c)] "Geschäftsvorfallspezifische
    // Parameter existieren nicht."
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    assert_decodes(b"HIMTFS:30:1:4+1+1+0'", &HimtfsV1 { max_orders, min_signatures, security_class });
    let (max_orders, min_signatures) = (num(1), num(1));
    assert_decodes(b"HITMLS:32:1:4+1+1+0'", &HitmlsV1 { max_orders, min_signatures, security_class });
}
