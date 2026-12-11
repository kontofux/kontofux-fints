//! The camt vectors are valid against the official ISO 20022 schemas, so
//! that what the reader is tested on is what banks may send. Skipped where
//! a schema is not available (see `support::xsd`).

use crate::support::vector;
use crate::support::xsd::validate;

#[test]
fn the_camt_vectors_are_valid_against_their_schemas() {
    for (schema, path) in [
        ("camt.053.001.08", "camt/camt053_v08.xml"),
        ("camt.053.001.08", "camt/camt053_v08_pages.xml"),
        ("camt.053.001.08", "camt/camt053_v08_detailed.xml"),
        ("camt.052.001.02", "camt/camt052_v02_detailed.xml"),
        ("camt.052.001.08", "camt/camt052_v08.xml"),
        ("camt.052.001.08", "camt/camt052_v08_pending.xml"),
        ("camt.052.001.02", "camt/camt052_v02.xml"),
        ("camt.053.001.02", "camt/camt053_v02.xml"),
        ("camt.054.001.08", "camt/camt054_v08.xml"),
        ("camt.054.001.02", "camt/camt054_v02.xml"),
    ] {
        validate(schema, &vector(path));
    }
}
