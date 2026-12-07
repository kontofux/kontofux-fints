//! Written documents are valid against the German banking industry's
//! technical validation subsets (DFÜ agreement, appendix 3: "The DK
//! provides Technical Validation Subsets (TVS, schema files)"):
//! pain.008.001.08_GBIC_5 and pain.008.001.02_GBIC_3. Skipped where a
//! schema is not available (see `support::xsd`).

use super::{amended, b2b_one_off, batch, core_first, same_bank, swiss, written};
use crate::support::vector;
use crate::support::xsd::validate;

const EXPECTED: [(&str, &str); 8] = [
    ("pain.008.001.08", "pain008/core_first_v08.xml"),
    ("pain.008.001.02", "pain008/core_first_v02.xml"),
    ("pain.008.001.08", "pain008/b2b_oneoff_v08.xml"),
    ("pain.008.001.08", "pain008/batch_v08.xml"),
    ("pain.008.001.08", "pain008/amendment_v08.xml"),
    ("pain.008.001.08", "pain008/same_bank_v08.xml"),
    ("pain.008.001.08", "pain008/address_v08.xml"),
    ("pain.008.001.02", "pain008/address_v02.xml"),
];

#[test]
fn the_expected_documents_are_valid_against_their_schemas() {
    for (schema, path) in EXPECTED {
        validate(schema, &vector(path));
    }
}

#[test]
fn written_documents_are_valid_against_their_schemas() {
    for initiation in [core_first(), b2b_one_off(), batch(), amended(), same_bank(), swiss()] {
        for schema in ["pain.008.001.08", "pain.008.001.02"] {
            validate(schema, written(&initiation, schema).as_bytes());
        }
    }
}
