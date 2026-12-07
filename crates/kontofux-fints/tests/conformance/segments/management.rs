//! [PINTAN C.1 to C.3] the management of PIN and TAN media: PIN ändern,
//! sperren, Sperre aufheben (HKPAE, HKPSP, HKPSA and their parameters,
//! version 1); Mobilfunkverbindung registrieren, freischalten, ändern
//! (HKMTR, HKMTF, HKMTA 3), TAN-Medium deaktivieren/löschen (HKTML 2),
//! TAN-Medium an-/ummelden (HKTAU 3) and TAN-Generator Synchronisierung
//! (HKTSY 1) with their parameters [PINTAN D].
//!
//! The examples are built from the tables (the chapters show none). The
//! PIN, the TAN and the activation code are secrets: never in `Debug`.

use kontofux_fints::types::{Bic, Date, Iban, Pin, Tan, TanMediumName};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::element::SecretAn;
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::pintan::{
    ActivationParameters, HimtasV3, HimtbsV3, HimtfsV3, HimtrsV3, HimtssV3, HipaesV1, HipsasV1, HipspsV1, HitausV3,
    HitmlsV2, HitsysV1, HkmtaV3, HkmtbV3, HkmtfV3, HkmtrV3, HkmtsV3, HkpaeV1, HkpsaV1, HkpspV1, HktauV3, HktmlV2,
    HktsyV1, MediumRemoval, MobileParameters, SyncParameters, TanMediumClass,
};

use super::{malformed, missing};
use crate::support::segments::{
    an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, decode, num,
};

const KTI: &str = "DE89370400440532013000:TESTDEFFXXX";

fn date(year: u16, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn kti() -> Kti {
    let iban = Iban::parse("DE89370400440532013000").unwrap();
    Kti { iban: Some(iban), bic: Some(Bic::parse("TESTDEFFXXX").unwrap()), number: None, subaccount: None, bank: None }
}

fn medium(name: &str) -> TanMediumName {
    TanMediumName::new(name).unwrap()
}

#[test]
fn hkpae_carries_the_new_pin_and_never_shows_it() {
    // [PINTAN C.1.1 a)] "PIN `an ..99` O: Es ist die neue PIN anzugeben";
    // the old one is in the signature tail.
    let request = HkpaeV1 { pin: Some(Pin::new("54321".to_owned())) };
    assert_encodes(&request, 3, None, b"HKPAE:3:1+54321'");
    let decoded = decode::<HkpaeV1>(b"HKPAE:3:1+54321'").unwrap().segment;
    assert!(decoded.pin.as_ref().is_some_and(|pin| pin.matches("54321")));
    assert!(!format!("{decoded:?}").contains("54321"));
}

#[test]
fn hkpae_escapes_syntax_characters_of_the_pin() {
    // [Formals H.1.3] a PIN is an `an` value: `+ : ' ? @` are escaped.
    let request = HkpaeV1 { pin: Some(Pin::new("a+b?c".to_owned())) };
    assert_encodes(&request, 3, None, b"HKPAE:3:1+a?+b??c'");
}

#[test]
fn hkpae_refuses_a_pin_beyond_99_characters() {
    // [PINTAN C.1.1 a)] `an ..99`.
    let request = HkpaeV1 { pin: Some(Pin::new("1".repeat(100))) };
    assert_encode_fails(&request, EncodeError::TooLong { field: "pin", max: 99 });
}

#[test]
fn lock_and_unlock_are_the_segment_head_only() {
    // [PINTAN C.2.2 a), C.2.3 a)] only "Segmentkopf": PIN (and TAN) are in
    // the signature tail.
    assert_encodes(&HkpspV1 {}, 3, None, b"HKPSP:3:1'");
    assert_decodes(b"HKPSP:3:1'", &HkpspV1 {});
    assert_encodes(&HkpsaV1 {}, 3, None, b"HKPSA:3:1'");
    assert_decodes(b"HKPSA:3:1'", &HkpsaV1 {});
}

#[test]
fn pin_parameter_segments_have_no_parameters_of_their_own() {
    // [PINTAN C.1.1 c)] "Geschäftsvorfallspezifische Parameter existieren
    // nicht."
    // [PINTAN C.2.2 c), C.2.3 c)] the same for the lock and its lifting.
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    let parameters = HipaesV1 { max_orders, min_signatures, security_class };
    assert_decodes(b"HIPAES:30:1:4+1+1+0'", &parameters);
    assert_encodes(&parameters, 30, Some(4), b"HIPAES:30:1:4+1+1+0'");
    assert_decodes(b"HIPSPS:31:1:4+1+1+0'", &HipspsV1 { max_orders, min_signatures, security_class });
    assert_decodes(b"HIPSAS:32:1:4+1+1+0'", &HipsasV1 { max_orders, min_signatures, security_class });
}

#[test]
fn hkmtr_registers_a_phone_number_under_a_medium_name() {
    // [PINTAN C.3.4.1.1 a)] class M or B, Mobiltelefonnummer `an ..35`,
    // Bezeichnung des TAN-Mediums `an ..32`, SMS-Abbuchungskonto `kti` C,
    // Kontaktaufnahme `jn` C.
    let request = HkmtrV3 {
        class: TanMediumClass::Mobile,
        phone: an("01701234567"),
        name: medium("Mein Handy"),
        sms_account: Some(kti()),
        contact_allowed: Some(true),
    };
    let bytes = format!("HKMTR:3:3+M+01701234567+Mein Handy+{KTI}+J'");
    assert_encodes(&request, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &request);
    assert_round_trip::<HkmtrV3>(b"HKMTR:3:3+M+01701234567+Mein Handy'");
}

#[test]
fn hkmtr_table() {
    // [PINTAN C.3.4.1.1 a)] TAN-Medium-Klasse "M, B"; number and name M.
    missing::<HkmtrV3>(&[(b"HKMTR:3:3+M+01701234567'", "name"), (b"HKMTR:3:3+M'", "phone")]);
    malformed::<HkmtrV3>(&[(b"HKMTR:3:3+G+01701234567+Mein Handy'", "class")]);
}

#[test]
fn himtrs_says_what_a_registration_must_name() {
    // [PINTAN D "Parameter Mobilfunkverbindung registrieren #2"]
    // SMS-Abbuchungskonto erforderlich, Zustimmung zur Kontaktaufnahme
    // unterstützt.
    let parameters = HimtrsV3 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: MobileParameters { sms_account_required: false, contact_consent_supported: true },
    };
    assert_decodes(b"HIMTRS:31:3:4+1+1+0+N:J'", &parameters);
    assert_encodes(&parameters, 31, Some(4), b"HIMTRS:31:3:4+1+1+0+N:J'");
    // [PINTAN C.3.4.3.1 c)] the change has the same group; [C.3.4.2.1 c)]
    // the activation none of its own.
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    let change = HimtasV3 { max_orders, min_signatures, security_class, parameters: parameters.parameters };
    assert_decodes(b"HIMTAS:33:3:4+1+1+0+N:J'", &change);
    assert_decodes(b"HIMTFS:32:3:4+1+1+0'", &HimtfsV3 { max_orders, min_signatures, security_class });
}

#[test]
fn hkmtf_activates_with_the_code_and_never_shows_it() {
    // [PINTAN C.3.4.2.1 a)] class, name, Freischaltcode `an ..64` (#2).
    let request = HkmtfV3 {
        class: TanMediumClass::Mobile,
        name: medium("Mein Handy"),
        activation_code: SecretAn::new("ACT-4711").unwrap(),
    };
    assert_encodes(&request, 3, None, b"HKMTF:3:3+M+Mein Handy+ACT-4711'");
    assert_decodes(b"HKMTF:3:3+M+Mein Handy+ACT-4711'", &request);
    assert!(!format!("{request:?}").contains("ACT-4711"));
    missing::<HkmtfV3>(&[(b"HKMTF:3:3+M+Mein Handy'", "activation_code")]);
}

#[test]
fn hkmta_renames_and_renumbers_a_phone() {
    // [PINTAN C.3.4.3.1 a)] class, number, old and new name.
    let request = HkmtaV3 {
        class: TanMediumClass::Mobile,
        phone: an("01709876543"),
        old_name: medium("Mein Handy"),
        new_name: medium("Neues Handy"),
        sms_account: None,
        contact_allowed: None,
    };
    let bytes = b"HKMTA:3:3+M+01709876543+Mein Handy+Neues Handy'";
    assert_encodes(&request, 3, None, bytes);
    assert_decodes(bytes, &request);
    missing::<HkmtaV3>(&[(b"HKMTA:3:3+M+01709876543+Mein Handy'", "new_name")]);
}

#[test]
fn hktml_deactivates_or_deletes_a_medium() {
    // [PINTAN C.3.4.4.1 a)] class; TAN-Listennummer M for L; name M for M
    // and B; Deaktivieren/Löschen D or L [PINTAN D].
    let phone = HktmlV2 {
        class: TanMediumClass::Mobile,
        list_number: None,
        name: Some(medium("Mein Handy")),
        removal: MediumRemoval::Delete,
    };
    assert_encodes(&phone, 3, None, b"HKTML:3:2+M++Mein Handy+L'");
    assert_decodes(b"HKTML:3:2+M++Mein Handy+L'", &phone);
    let generator =
        HktmlV2 { class: TanMediumClass::Generator, list_number: None, name: None, removal: MediumRemoval::Deactivate };
    assert_encodes(&generator, 3, None, b"HKTML:3:2+G+++D'");
    malformed::<HktmlV2>(&[(b"HKTML:3:2+G+++X'", "removal")]);
}

#[test]
fn hktml_names_the_medium_its_class_requires() {
    // [PINTAN C.3.4.4.1 a)] "M: DE TAN-Medium-Klasse = M oder B" for the
    // name, "= L" for the list number; N otherwise.
    let unnamed =
        HktmlV2 { class: TanMediumClass::Mobile, list_number: None, name: None, removal: MediumRemoval::Delete };
    assert_encode_fails(&unnamed, EncodeError::Missing { field: "name" });
    let named_generator = HktmlV2 {
        class: TanMediumClass::Generator,
        list_number: None,
        name: Some(medium("Mein Handy")),
        removal: MediumRemoval::Delete,
    };
    assert_encode_fails(&named_generator, EncodeError::NotAllowed { field: "name" });
    missing::<HktmlV2>(&[(b"HKTML:3:2+L+++D'", "list_number")]);
}

#[test]
fn hitmls_has_no_parameters_of_its_own() {
    // [PINTAN C.3.4.4.1 c)] HITMLS version 2 (the chapter's name; the
    // overview F.1 spells it HIMTLS).
    let parameters = HitmlsV2 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_decodes(b"HITMLS:32:2:4+1+1+0'", &parameters);
}

fn hktau() -> HktauV3 {
    HktauV3 {
        class: TanMediumClass::Generator,
        card_number: Some(an("5312345678")),
        card_sequence: Some(an("1")),
        card_kind: None,
        account: None,
        valid_from: None,
        valid_until: Some(date(2029, 12, 31)),
        iccsn: None,
        list_number: None,
        atc: Some(num(12345)),
        tan: Some(Tan::new("987654".to_owned())),
    }
}

#[test]
fn hktau_activates_a_card_with_atc_and_tan() {
    // [PINTAN C.3.2 a)] class G: Kartennummer M, Kartenfolgenummer, gültig
    // bis ("9912" becomes 19991231), ATC and TAN where the BPD require them.
    let bytes = b"HKTAU:3:3+G+5312345678+1++++20291231+++12345+987654'";
    assert_encodes(&hktau(), 3, None, bytes);
    let decoded = decode::<HktauV3>(bytes).unwrap().segment;
    assert_eq!(decoded.card_number, Some(an("5312345678")));
    assert_eq!(decoded.valid_until, Some(date(2029, 12, 31)));
    assert_eq!(decoded.atc, Some(num(12345)));
    assert!(decoded.tan.as_ref().is_some_and(|tan| tan.matches("987654")));
    assert!(!format!("{decoded:?}").contains("987654"));
}

#[test]
fn hktau_needs_the_card_number_for_a_generator() {
    // [PINTAN C.3.2 a)] Kartennummer "M: DE TAN-Medium-Klasse = G".
    let without = HktauV3 { card_number: None, ..hktau() };
    assert_encode_fails(&without, EncodeError::Missing { field: "card_number" });
}

#[test]
fn hitaus_says_what_an_activation_must_name() {
    // [PINTAN D "Parameter TAN-Generator an- bzw. ummelden #3"] five `jn`
    // and the card kinds, "M: wenn Eingabe Kartenart zulässig = J".
    let parameters = HitausV3 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ActivationParameters {
            list_number_input: false,
            card_sequence_input: true,
            atc_and_tan_required: true,
            card_kind_allowed: true,
            account_required: false,
            card_kinds: vec![num(1), num(2)],
        },
    };
    let bytes = b"HITAUS:33:3:4+1+1+0+N:J:J:J:N:1:2'";
    assert_decodes(bytes, &parameters);
    assert_encodes(&parameters, 33, Some(4), bytes);
}

#[test]
fn hktsy_carries_counter_and_tan() {
    // [PINTAN C.3.3 a)] ATC `num ..5` M, TAN `an ..99` M, card number and
    // sequence C.
    let request = HktsyV1 {
        atc: num(12345),
        tan: Tan::new("987654".to_owned()),
        card_number: Some(an("5312345678")),
        card_sequence: Some(an("1")),
    };
    let bytes = b"HKTSY:3:1+12345+987654+5312345678+1'";
    assert_encodes(&request, 3, None, bytes);
    let decoded = decode::<HktsyV1>(b"HKTSY:3:1+12345+987654'").unwrap().segment;
    assert_eq!(decoded.atc, num(12345));
    assert!(decoded.tan.matches("987654"));
    assert_eq!(decoded.card_number, None);
    assert!(!format!("{decoded:?}").contains("987654"));
    missing::<HktsyV1>(&[(b"HKTSY:3:1+12345'", "tan")]);
}

#[test]
fn hitsys_says_whether_the_card_is_named() {
    // [PINTAN D "Parameter TAN-Generator Synchronisierung"] two `jn`.
    let parameters = HitsysV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: SyncParameters { card_number_input: true, card_sequence_input: false },
    };
    assert_decodes(b"HITSYS:34:1:4+1+1+0+J:N'", &parameters);
    assert_encodes(&parameters, 34, Some(4), b"HITSYS:34:1:4+1+1+0+J:N'");
}

#[test]
fn hkmts_is_the_registration_under_its_second_identifier() {
    // [PINTAN C.3.4.1.1] "Dieser Geschäftsvorfall kann auch mit der
    // Segmentkennung HKMTS verwendet werden": the table of HKMTR; its
    // parameters are HIMTSS by the rule of [Formals D.6].
    let request = HkmtsV3 {
        class: TanMediumClass::Mobile,
        phone: an("01701234567"),
        name: medium("Mein Handy"),
        sms_account: Some(kti()),
        contact_allowed: None,
    };
    let bytes = format!("HKMTS:3:3+M+01701234567+Mein Handy+{KTI}'");
    assert_encodes(&request, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &request);
    let parameters = HimtssV3 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: MobileParameters { sms_account_required: true, contact_consent_supported: false },
    };
    assert_decodes(b"HIMTSS:35:3:4+1+1+0+J:N'", &parameters);
}

#[test]
fn hkmtb_is_the_change_under_its_second_identifier() {
    // [PINTAN C.3.4.3.1] "Dieser Geschäftsvorfall kann auch mit der
    // Segmentkennung HKMTB verwendet werden": the table of HKMTA, HIMTBS.
    let request = HkmtbV3 {
        class: TanMediumClass::Mobile,
        phone: an("01709876543"),
        old_name: medium("Mein Handy"),
        new_name: medium("Neues Handy"),
        sms_account: None,
        contact_allowed: Some(false),
    };
    let bytes = b"HKMTB:3:3+M+01709876543+Mein Handy+Neues Handy++N'";
    assert_encodes(&request, 3, None, bytes);
    assert_decodes(bytes, &request);
    assert_round_trip::<HimtbsV3>(b"HIMTBS:36:3:4+1+1+0+N:J'");
}

#[test]
fn the_phone_segments_name_a_phone_or_a_bilateral_medium() {
    // [PINTAN C.3.4.1.1 a), C.3.4.2.1 a), C.3.4.3.1 a)] TAN-Medium-Klasse
    // "M, B" in HKMTR, HKMTS, HKMTF, HKMTA and HKMTB.
    assert_round_trip::<HkmtrV3>(b"HKMTR:3:3+B+01701234567+Mein Handy'");
    malformed::<HkmtsV3>(&[(b"HKMTS:3:3+L+01701234567+Mein Handy'", "class")]);
    malformed::<HkmtfV3>(&[(b"HKMTF:3:3+G+Mein Handy+ACT-4711'", "class")]);
    malformed::<HkmtaV3>(&[(b"HKMTA:3:3+S+01709876543+Mein Handy+Neues Handy'", "class")]);
    malformed::<HkmtbV3>(&[(b"HKMTB:3:3+A+01709876543+Mein Handy+Neues Handy'", "class")]);
    let generator = HkmtfV3 {
        class: TanMediumClass::Generator,
        name: medium("Mein Handy"),
        activation_code: SecretAn::new("X").unwrap(),
    };
    assert_encode_fails(&generator, EncodeError::Invalid { field: "class" });
}

#[test]
fn hktau_names_the_card_for_a_generator_only() {
    // [PINTAN C.3.2 a)] the card's elements "N: sonst" for other classes;
    // TAN-Listennummer for class L only.
    let list = HktauV3 {
        class: TanMediumClass::List,
        card_number: None,
        card_sequence: None,
        card_kind: None,
        account: None,
        valid_from: None,
        valid_until: None,
        iccsn: None,
        list_number: Some(an("4711")),
        atc: None,
        tan: None,
    };
    assert_encodes(&list, 3, None, b"HKTAU:3:3+L++++++++4711'");
    let with_atc = HktauV3 { atc: Some(num(1)), ..list };
    assert_encode_fails(&with_atc, EncodeError::NotAllowed { field: "atc" });
    let listed_generator = HktauV3 { list_number: Some(an("4711")), ..hktau() };
    assert_encode_fails(&listed_generator, EncodeError::NotAllowed { field: "list_number" });
}
