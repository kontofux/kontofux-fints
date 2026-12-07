//! Written documents are valid against the official schemas: the German
//! banking industry's technical validation subsets (DFÜ agreement,
//! appendix 3: "The DK provides Technical Validation Subsets (TVS, schema
//! files)") where they exist, the ISO 20022 schema otherwise. Skipped where
//! a schema is not available (see `support::xsd`).

use super::{batch, german, instant, scheduled, single, written};
use crate::support::vector;
use crate::support::xsd::validate;

const EXPECTED: [(&str, &str); 7] = [
    ("pain.001.001.09", "pain001/single_v09.xml"),
    ("pain.001.001.03", "pain001/single_v03.xml"),
    ("pain.001.003.03", "pain001/single_v003_03.xml"),
    ("pain.001.001.09", "pain001/scheduled_v09.xml"),
    ("pain.001.001.09", "pain001/batch_v09.xml"),
    ("pain.001.001.09", "pain001/instant_v09.xml"),
    ("pain.001.001.09", "pain001/german_v09.xml"),
];

#[test]
fn the_expected_documents_are_valid_against_their_schemas() {
    for (schema, path) in EXPECTED {
        validate(schema, &vector(path));
    }
}

#[test]
fn written_documents_are_valid_against_their_schemas() {
    for schema in ["pain.001.001.09", "pain.001.001.03", "pain.001.003.03"] {
        validate(schema, written(&single(), schema).as_bytes());
    }
    for initiation in [scheduled(), batch(), instant(), german()] {
        validate("pain.001.001.09", written(&initiation, "pain.001.001.09").as_bytes());
    }
}

#[test]
fn the_schema_location_is_written_where_the_caller_asks_for_it() {
    // Every example of [DK 26.11] has `xsi:schemaLocation`;
    // the standard does not require it, so it is an option, off by default.
    use kontofux_fints_formats::pain001::{self, WriteOptions};
    let schema = kontofux_fints_formats::iso20022::Schema::parse("pain.001.001.09").unwrap();
    let options = WriteOptions::default().with_schema_location();
    let document = pain001::write_with(&single(), schema, options).unwrap();
    let text = String::from_utf8(document.xml().to_vec()).unwrap();
    assert!(text.contains(
        r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pain.001.001.09" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="urn:iso:std:iso:20022:tech:xsd:pain.001.001.09 pain.001.001.09.xsd">"#
    ));
    validate("pain.001.001.09", document.xml());
    assert!(!written(&single(), "pain.001.001.09").contains("schemaLocation"));
}
