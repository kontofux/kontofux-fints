//! Each administrative, security and PIN/TAN segment version: its table
//! from the specification (status, format, length, code values), an example
//! decoded, the canonical encoding and the round trip.
//!
//! Conventions, the same for every segment:
//!
//! - Mandatory element empty: [`SegmentError::Missing`] naming the field.
//! - Element not in its format, or a code outside its list:
//!   [`SegmentError::Malformed`] naming the field.
//! - A text (`an`, `txt`, `id`) longer than its maximum: the deviation
//!   `LengthExceeded`, an error in `Strict` mode and accepted in `Tolerant`
//!   mode [ARCHITECTURE §14.1].
//! - A conditional element in the wrong state when writing:
//!   [`EncodeError::Missing`] or [`EncodeError::NotAllowed`].
//!
//! [`SegmentError::Missing`]: kontofux_fints::v3::segment::SegmentError::Missing
//! [`SegmentError::Malformed`]: kontofux_fints::v3::segment::SegmentError::Malformed
//! [`EncodeError::Missing`]: kontofux_fints::v3::segment::EncodeError::Missing
//! [`EncodeError::NotAllowed`]: kontofux_fints::v3::segment::EncodeError::NotAllowed

mod admin;
mod bank_message;
mod compressed;
mod feedback;
mod keys;
mod management;
mod management_older;
mod media;
mod methods;
mod parameters;
mod pintan_info;
mod roles;
mod security;
mod security_methods;
mod tolerance;
mod two_step;

use std::fmt::Debug;

use kontofux_fints::compat::DeviationKind;
use kontofux_fints::v3::segment::{Segment, SegmentError};

use crate::support::segments::{assert_malformed, assert_missing, decode, decode_tolerant};
use crate::support::wire::show;

/// Every `(bytes, field)` lacks the mandatory field `field`.
pub(crate) fn missing<S: Segment + Debug>(cases: &[(&[u8], &'static str)]) {
    for (bytes, field) in cases {
        assert_missing::<S>(bytes, field);
    }
}

/// Every `(bytes, field)` has field `field` outside its format.
pub(crate) fn malformed<S: Segment + Debug>(cases: &[(&[u8], &'static str)]) {
    for (bytes, field) in cases {
        assert_malformed::<S>(bytes, field);
    }
}

/// `bytes` has a text longer than its definition: refused in `Strict`
/// mode, accepted with the deviation in `Tolerant` mode.
pub(crate) fn too_long<S: Segment + Debug>(bytes: &[u8]) {
    match decode::<S>(bytes) {
        Err(SegmentError::Deviation(deviation)) => {
            assert_eq!(deviation.kind(), DeviationKind::LengthExceeded, "{}", show(bytes));
        }
        other => panic!("strict mode gave {other:?} for {}", show(bytes)),
    }
    let (result, deviations) = decode_tolerant::<S>(bytes);
    assert!(result.is_ok(), "tolerant mode gave {result:?} for {}", show(bytes));
    let kinds: Vec<_> = deviations.iter().map(|deviation| deviation.kind()).collect();
    assert_eq!(kinds, [DeviationKind::LengthExceeded], "{}", show(bytes));
}
