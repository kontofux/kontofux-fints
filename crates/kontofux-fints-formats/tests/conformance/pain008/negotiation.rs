//! Which schema to write: the bank lists the pain messages it accepts
//! ([Messages D "Unterstützte SEPA pain messages"]), among them the "SEPA
//! Lastschrift Kunde-Bank" schemas a direct debit must use ([Messages
//! C.10.2.5.4.1] "Erlaubtes „SEPA Lastschrift Kunde-Bank“-Schema lt.
//! HISPAS"), and a document is submitted under that name.

use kontofux_fints_formats::pain008;

use super::{core_first, schema};

#[test]
fn the_supported_schemas_are_those_of_the_dk_validation_subsets() {
    // [DK 2.2.2] pain.008.001.08 (GBIC 5); the 2009 version pain.008.001.02
    // (GBIC 3) for older bank systems.
    let names: Vec<String> = pain008::SUPPORTED.iter().map(ToString::to_string).collect();
    assert_eq!(names, ["pain.008.001.08", "pain.008.001.02"]);
}

#[test]
fn the_best_schema_both_sides_have_is_chosen_with_the_bank_s_spelling() {
    let offered = [
        "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09",
        "urn:iso:std:iso:20022:tech:xsd:pain.008.001.02",
        "urn:iso:std:iso:20022:tech:xsd:pain.008.001.08",
    ];
    assert_eq!(pain008::choose(&offered), Some((schema("pain.008.001.08"), 2)));
    assert_eq!(pain008::choose(&offered[..2]), Some((schema("pain.008.001.02"), 1)));
}

#[test]
fn the_first_generation_spellings_are_recognised() {
    // [Messages D "Unterstützte SEPA pain messages"]: for the first
    // generation "sind weiterhin die bisherigen Regelungen (Angabe der URI
    // bzw. "sepade.pain.00x.001.0y.xsd") zugelassen".
    let offered = ["sepade.pain.008.001.02.xsd"];
    assert_eq!(pain008::choose(&offered), Some((schema("pain.008.001.02"), 0)));
}

#[test]
fn a_bank_that_accepts_no_supported_schema_gets_none() {
    // pain.008.003.02 and pain.008.002.02 are German variants the writer
    // does not produce; a pain.001 is no direct debit.
    let offered = [
        "urn:iso:std:iso:20022:tech:xsd:pain.008.003.02",
        "urn:iso:std:iso:20022:tech:xsd:pain.008.002.02",
        "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09",
    ];
    assert_eq!(pain008::choose(&offered), None);
}

#[test]
fn every_supported_schema_can_be_written_and_others_are_refused() {
    for schema in pain008::SUPPORTED {
        assert_eq!(pain008::write(&core_first(), schema).unwrap().schema(), schema);
    }
    let other = schema("pain.001.001.09");
    assert_eq!(
        pain008::write(&core_first(), other),
        Err(kontofux_fints_formats::WriteError::UnsupportedSchema("pain.001.001.09".to_owned()))
    );
}
