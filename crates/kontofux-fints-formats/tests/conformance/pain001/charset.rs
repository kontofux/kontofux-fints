//! The character set policy of the writer. [DK 2.1] "Character Set": the
//! basic Latin set of the EPC implementation guidelines, and "further
//! characters which have been additionally permitted", which "the financial
//! institutions commit themselves to" adopt: `Ä Ö Ü ä ö ü`, `ß`, `&`.
//! [DK 2.3.1]: `MsgId`, `PmtInfId`, `InstrId`, `EndToEndId` are restricted
//! to the basic set by a pattern. The policy is the caller's explicit
//! choice (`pain001::write_with`): the German set by default, the basic set
//! as the strict opt-in; nothing is ever replaced.

use kontofux_fints_formats::WriteError;
use kontofux_fints_formats::charset::CharacterSet;
use kontofux_fints_formats::pain001::{self, Account, Initiation, Remittance};

use super::{
    created, debtor, german, invalid, outcome, outcome_with, single, to_erika, transfer_to, with_transfer, written,
};
use crate::support::{iban, vector};

#[test]
fn the_default_policy_is_the_german_set() {
    assert_eq!(CharacterSet::default(), CharacterSet::Dk);
}

#[test]
fn the_german_characters_are_written_as_they_are_in_every_text() {
    // [DK 2.1]: umlauts, ß and & are permitted; the writer converts
    // nothing. Names keep their umlauts (by design: Verification of
    // Payee compares them).
    let expected = String::from_utf8(vector("pain001/german_v09.xml")).unwrap();
    assert_eq!(written(&german(), "pain.001.001.09"), expected);
}

#[test]
fn an_ampersand_is_escaped_in_element_content() {
    // [DK 2.1] footnote 9: "The rules on the encoding of special characters
    // functioning as control characters in XML messages are to be
    // observed".
    let xml = written(&transfer_to("Müller & Söhne"), "pain.001.001.09");
    assert!(xml.contains("<Nm>Müller &amp; Söhne</Nm>"), "{xml}");
}

#[test]
fn characters_outside_the_german_set_are_refused_naming_the_field() {
    // [DK 2.1]: only the listed characters; the writer refuses, it does not
    // replace ("never silent replacement").
    for character in ['@', '€', '_', '"', '<', '!', '#', 'é', 'ñ', '\n'] {
        let name = format!("A{character}B");
        assert_eq!(outcome(&transfer_to(&name)), invalid("Nm", character, 1), "{character:?}");
    }
}

#[test]
fn the_strict_policy_refuses_the_german_characters_naming_the_field() {
    // The EPC basic set, chosen explicitly.
    assert_eq!(outcome_with(&transfer_to("Erika Müller"), CharacterSet::Epc), invalid("Nm", 'ü', 7));
    assert_eq!(outcome_with(&transfer_to("A & B"), CharacterSet::Epc), invalid("Nm", '&', 2));
    let remittance = to_erika().with_remittance(Remittance::Unstructured("Grüße".to_owned()));
    assert_eq!(outcome_with(&with_transfer(remittance), CharacterSet::Epc), invalid("Ustrd", 'ü', 2));
}

#[test]
fn the_strict_policy_checks_the_debtor_as_well() {
    let debtor = Account::new("Jörg Weiß", iban("DE89370400440532013000"));
    let initiation = Initiation::new("MSG-1", created(), debtor).with_transfer(to_erika());
    assert_eq!(outcome_with(&initiation, CharacterSet::Epc), invalid("Nm", 'ö', 1));
}

#[test]
fn text_of_the_basic_set_is_written_the_same_under_either_policy() {
    let schema = super::schema("pain.001.001.09");
    let german = pain001::write_with(&single(), schema, CharacterSet::Dk).unwrap();
    let strict = pain001::write_with(&single(), schema, CharacterSet::Epc).unwrap();
    assert_eq!(german.xml(), strict.xml());
}

#[test]
fn identifications_stay_in_the_basic_set_under_the_german_policy() {
    // [DK 2.3.1]: MsgId, PmtInfId, InstrId and EndToEndId follow the pattern
    // ([A-Za-z0-9]|[+?/\-:().,' ]){1,35}.
    let message = Initiation::new("MSG-Ä", created(), debtor()).with_transfer(to_erika());
    assert_eq!(outcome(&message), invalid("MsgId", 'Ä', 4));
    assert_eq!(outcome(&with_transfer(to_erika().with_end_to_end_id("RE-Müller"))), invalid("EndToEndId", 'ü', 4));
    assert_eq!(outcome(&with_transfer(to_erika().with_end_to_end_id("RE&42"))), invalid("EndToEndId", '&', 2));
}

#[test]
fn lengths_count_characters_not_bytes() {
    // [DK 2.1] "Names ... have 70 characters at maximum"; [DK 2.2.1.7] Ustrd
    // Max140Text: an umlaut is one character, two bytes of UTF-8.
    assert_eq!(outcome(&transfer_to(&"ß".repeat(70))), Ok(()));
    let long = |length: usize| to_erika().with_remittance(Remittance::Unstructured("ü".repeat(length)));
    assert_eq!(outcome(&with_transfer(long(140))), Ok(()));
    assert_eq!(outcome(&with_transfer(long(141))), Err(WriteError::Length { field: "Ustrd", max: 140 }));
}

#[test]
fn asterisk_dollar_and_percent_are_written_under_the_german_policy_only() {
    // [DK 2.1] version 26.11: "*", "$" and "%" are among the further
    // permitted characters; the strict policy is the basic set.
    let remittance = to_erika().with_remittance(Remittance::Unstructured("Rabatt 5 % * 2 $".to_owned()));
    assert_eq!(outcome(&with_transfer(remittance.clone())), Ok(()));
    assert!(written(&with_transfer(remittance.clone()), "pain.001.001.09").contains("<Ustrd>Rabatt 5 % * 2 $</Ustrd>"));
    assert_eq!(outcome_with(&with_transfer(remittance), CharacterSet::Epc), invalid("Ustrd", '%', 9));
}
