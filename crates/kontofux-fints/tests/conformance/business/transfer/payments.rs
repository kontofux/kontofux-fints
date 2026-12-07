//! Helpers of the payment modules (single, instant, scheduled and batch
//! transfers). All four requests share the structure of HKCCS (account,
//! descriptor, pain document): the wire forms of the shared example values
//! and the payment-specific generated values are here; the general ones
//! come from [`values`](crate::business::values).

use kontofux_fints::types::SepaDescriptor;
use kontofux_fints::v3::segment::Role;
use kontofux_fints::v3::segment::group::Btg;

use crate::business::values::{PAIN_001, descriptor, eur};
use crate::support::generate::Generator;

/// The wire form of [`values::kti`](crate::business::values::kti), a
/// literal for `concat!`.
macro_rules! account_wire {
    () => {
        "DE89370400440532013000:TESTDEFFXXX"
    };
}

/// The wire form of [`PAIN_001`]: the colons are escaped [Formals H.1.3].
macro_rules! schema_wire {
    () => {
        "urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09"
    };
}

/// The wire form of [`values::pain`](crate::business::values::pain):
/// binary data, not escaped [Formals H.1.4].
macro_rules! pain_wire {
    () => {
        "@47@<Document><Ustrd>A+B:C?D'E@F</Ustrd></Document>"
    };
}

pub(crate) use {account_wire, pain_wire, schema_wire};

/// Seeds per property; every run checks the same cases.
pub(crate) const CASES: u64 = 200;

/// Identifier, version and kind of a segment type, from
/// [`segment_row`](crate::business::values::segment_row).
pub(crate) type Row = (String, u16, Role);

/// Every `(row, id, version, role)` matches.
pub(crate) fn assert_rows(rows: &[(Row, &str, u16, Role)]) {
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), *version, *role), (*expected_id, *expected_version, *expected_role));
    }
}

/// `None`, `Some(true)` or `Some(false)`: a conditional `jn`.
pub(crate) fn flag(generator: &mut Generator) -> Option<bool> {
    *generator.pick(&[None, Some(true), Some(false)])
}

/// A pain.001 schema; the descriptor's colons must be escaped.
pub(crate) fn schema(generator: &mut Generator) -> SepaDescriptor {
    const SCHEMAS: &[&str] = &[
        PAIN_001,
        "urn:iso:std:iso:20022:tech:xsd:pain.001.001.03",
        "urn:iso:std:iso:20022:tech:xsd:pain.001.002.03",
        // [Messages D "Unterstützte SEPA-Datenformate"] first generation.
        "sepade.pain.001.001.02.xsd",
    ];
    let urn = *generator.pick(SCHEMAS);
    descriptor(urn)
}

/// Up to three schemas ("Unterstützte SEPA-Datenformate", at most 9).
pub(crate) fn schemas(generator: &mut Generator) -> Vec<SepaDescriptor> {
    (0..generator.below(4)).map(|_| schema(generator)).collect()
}

/// A positive euro amount in the shortest form of `wrt` [Formals B.4.1].
pub(crate) fn amount(generator: &mut Generator) -> Btg {
    let scale = generator.below(3) as u8;
    let mut mantissa = 1 + generator.below(1_000_000_000) as i64;
    if scale > 0 && mantissa % 10 == 0 {
        mantissa += 1;
    }
    eur(mantissa, scale)
}
