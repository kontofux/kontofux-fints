//! SEPA direct debits [Messages C.10.2.5, C.10.2.6, C.10.3.2, C.10.3.3]:
//! every segment version of the transactions banks offer, CORE (HKD…) and
//! B2B (HKB…) alike, with the parameter groups of [Messages D] and the
//! coded lead times.
//!
//! | Specification | Segments (versions) | Module |
//! |---|---|---|
//! | [Messages C.10.2.5.4.1, C.10.2.5.4.2, C.10.2.6.2.1, C.10.2.6.2.2] submit a single debit | HKDSE, HIDSE, HIDSES, HKBSE, HIBSE, HIBSES (1, 2) | [`single`] |
//! | [Messages C.10.3.2.2.1, C.10.3.2.2.2, C.10.3.3.2.1, C.10.3.3.2.2] submit a batch | HKDME, HIDME, HIDMES, HKBME, HIBME, HIBMES (1, 2) | [`batch`] |
//! | [Messages C.10.2.5.4.5, C.10.2.5.4.6, C.10.2.6.2.4, C.10.2.6.2.5, C.10.3.2.2.4, C.10.3.3.2.3] list the pending debits | HKDBS, HIDBS, HIDBSS, HKBBS, HIBBS, HIBBSS (1, 2); HKDMB, HIDMB, HIDMBS, HKBMB, HIBMB, HIBMBS (1) | [`list`] |
//! | [Messages C.10.2.5.4.4, C.10.2.6.2.3] change a pending debit | HKDSA, HIDSA, HIDSAS, HKBSA, HIBSA, HIBSAS (1) | [`modify`] |
//! | [Messages C.10.2.5.4.7, C.10.2.6.2.6, C.10.3.2.2.5, C.10.3.3.2.4] cancel a pending debit or batch | HKDSL, HIDSLS, HKBSL, HIBSLS, HKDML, HIDMLS, HKBML, HIBMLS (1) | [`cancel`] |
//! | [Messages C.10.2.5.2, C.10.2.5.3] the payer's side: the debits that can be returned, the return of one | HKDSB, HIDSB, HIDSBS, HKDSW, HIDSWS (1) | [`returned`] |
//! | [Messages D] Minimale/Maximale Vorlaufzeit SEPA-Lastschrift, -Firmenlastschrift | the coded lead times of version 2 | [`lead`] |
//!
//! The document is the synthetic one of [`values`](super::values) (its
//! content is transparent to FinTS), under the pain.008 schema.

mod batch;
mod cancel;
mod lead;
mod list;
mod modify;
mod returned;
mod single;

use kontofux_fints::types::SepaDescriptor;
use kontofux_fints::v3::segment::element::Num;
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::values::descriptor;
use crate::support::segments::num;

/// The pain.008 schema of the examples.
pub const PAIN_008: &str = "urn:iso:std:iso:20022:tech:xsd:pain.008.001.08";

/// The wire form of [`PAIN_008`]: the colons are escaped [Formals H.1.3].
macro_rules! debit_schema_wire {
    () => {
        "urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.008.001.08"
    };
}

pub(crate) use debit_schema_wire;

/// [`PAIN_008`] as a descriptor.
pub fn pain_008() -> SepaDescriptor {
    descriptor(PAIN_008)
}

/// The three elements of Formals D.6 every parameter segment starts with:
/// one order, one signature, security class 0.
pub fn head() -> (Num<3>, Num<1>, SecurityClass) {
    (num(1), num(1), SecurityClass::None)
}
