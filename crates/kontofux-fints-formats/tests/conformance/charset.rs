//! The SEPA character sets and the conversion of text into the basic one:
//! DFÜ agreement, appendix 3, version 26.11, 2.1 "Character Set" (cited as
//! `[DK 2.1]`), and the library's conversion for text that must be
//! sent in the basic set (`charset::convert`).

use kontofux_fints_formats::charset::{self, CharacterSet, InvalidCharacter};

/// The characters German banks accept beyond the basic set ([DK 2.1]:
/// umlauts, S sharp, ampersand).
const GERMAN: &str = "ÄÖÜäöüß&";

#[test]
fn the_german_set_is_the_basic_set_and_the_characters_german_banks_add() {
    for character in GERMAN.chars() {
        assert!(CharacterSet::Dk.contains(character), "{character}");
        assert!(!CharacterSet::Epc.contains(character), "{character}");
    }
    for character in "aZ09 /-?:().,'+".chars() {
        assert!(CharacterSet::Dk.contains(character) && CharacterSet::Epc.contains(character), "{character:?}");
    }
    for character in "é@€_\"<>;=!#\n\t".chars() {
        assert!(!CharacterSet::Dk.contains(character), "{character:?}");
    }
}

#[test]
fn checking_in_a_set_names_the_first_character_outside_it() {
    assert_eq!(charset::check_in("Jörg & Söhne", CharacterSet::Dk), Ok(()));
    let outside = |character, position| Err(InvalidCharacter { character, position });
    assert_eq!(charset::check_in("Jörg@Söhne", CharacterSet::Dk), outside('@', 4));
    assert_eq!(charset::check_in("Jörg@Söhne", CharacterSet::Epc), outside('ö', 1));
}

#[test]
fn conversion_writes_out_umlauts_and_sharp_s_and_replaces_the_ampersand() {
    // The library's mapping; [DK 2.1] lists "AE, OE, UE, ae, oe, ue" and "ss"
    // as permitted alternatives and "+" for "&".
    for (german, basic) in
        [("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("Ä", "Ae"), ("Ö", "Oe"), ("Ü", "Ue"), ("ß", "ss"), ("&", "+")]
    {
        assert_eq!(charset::convert("Ustrd", german).unwrap().converted(), basic, "{german}");
    }
}

#[test]
fn converted_text_passes_the_strict_check() {
    let text = charset::convert("Ustrd", "Grüße an Müller & Söhne, Straße 1").unwrap().into_converted();
    assert_eq!(text, "Gruesse an Mueller + Soehne, Strasse 1");
    assert_eq!(charset::check_in(&text, CharacterSet::Epc), Ok(()));
}

#[test]
fn the_german_set_has_asterisk_dollar_and_percent_as_well() {
    // [DK 2.1] version 26.11, the table of "further characters which have
    // been additionally permitted": "*", "$", "%" (part of the German
    // set).
    for character in "*$%".chars() {
        assert!(CharacterSet::Dk.contains(character), "{character}");
        assert!(!CharacterSet::Epc.contains(character), "{character}");
    }
    assert_eq!(charset::check_in("100 % * 2 $", CharacterSet::Dk), Ok(()));
}

#[test]
fn asterisk_and_dollar_are_refused_and_percent_spelled_out_in_the_basic_set() {
    // [DK 2.1] lets a bank that cannot display "*", "$", "%" convert them
    // to ".". The library never does that silently (ARCHITECTURE.md
    // §21 item 22): a character without a sensible
    // replacement is an error naming it; "%" has one.
    for (text, character) in [("5 * 3", '*'), ("2 $", '$')] {
        assert_eq!(charset::convert("Ustrd", text).unwrap_err().character.character, character);
    }
    assert_eq!(charset::convert("Ustrd", "2 %").unwrap().converted(), "2 Prozent");
}
