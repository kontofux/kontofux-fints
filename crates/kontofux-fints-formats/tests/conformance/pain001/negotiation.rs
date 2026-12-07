//! Which schema to write: the bank lists the pain messages it accepts
//! ([Messages D "Unterstützte SEPA pain messages"]: "Jedes DE enthält eine
//! URN eines SEPA-Datenformates"; for the first generation also the URI
//! and "sepade.pain.00x.001.0y.xsd"), and a document is submitted under
//! that name ([Messages C.10.2.1] "SEPA Descriptor").

use kontofux_fints_formats::pain001;

use super::schema;

#[test]
fn the_best_schema_both_sides_have_is_chosen_with_the_bank_s_spelling() {
    let offered = [
        "urn:iso:std:iso:20022:tech:xsd:pain.008.001.08",
        "urn:iso:std:iso:20022:tech:xsd:pain.001.003.03",
        "sepade.pain.001.001.03.xsd",
        "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09",
    ];
    assert_eq!(pain001::choose(&offered), Some((schema("pain.001.001.09"), 3)));
    assert_eq!(pain001::choose(&offered[..3]), Some((schema("pain.001.001.03"), 2)));
    assert_eq!(pain001::choose(&offered[..2]), Some((schema("pain.001.003.03"), 1)));
}

#[test]
fn a_bank_that_accepts_no_supported_schema_gets_none() {
    // pain.001.002.03 and pain.001.001.02 are older German and ISO versions
    // the writer does not produce.
    let offered = ["urn:iso:std:iso:20022:tech:xsd:pain.001.002.03", "pain.001.001.02", "pain.008.001.02"];
    assert_eq!(pain001::choose(&offered), None);
}

#[test]
fn every_supported_schema_can_be_written() {
    let single = super::single();
    for schema in pain001::SUPPORTED {
        let document = pain001::write(&single, schema).unwrap();
        assert_eq!(document.schema(), schema);
    }
}
