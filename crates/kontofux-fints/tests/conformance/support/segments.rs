//! Single-segment decode and encode with the conformance mode spelled out,
//! and short constructors for element values.

use std::fmt::Debug;

use kontofux_fints::compat::{Conformance, Deviation, Deviations};
use kontofux_fints::types::{CustomerId, DialogId, SegmentId, SystemId, UserId};
use kontofux_fints::v3::segment::codec::{self, Decoded};
use kontofux_fints::v3::segment::element::{An, Country, Num, Token};
use kontofux_fints::v3::segment::group::Kik;
use kontofux_fints::v3::segment::{DecodeCx, EncodeError, Segment, SegmentError};

use super::wire::{assert_wire_eq, show};

/// Decodes one segment in `Strict` mode: every deviation is an error.
pub fn decode<S: Segment>(bytes: &[u8]) -> Result<Decoded<S>, SegmentError> {
    let mut deviations = Deviations::new();
    codec::from_bytes(bytes, &mut DecodeCx::new(Conformance::Strict, &mut deviations))
}

/// Decodes one segment in `Tolerant` mode and returns the deviations.
pub fn decode_tolerant<S: Segment>(bytes: &[u8]) -> (Result<Decoded<S>, SegmentError>, Vec<Deviation>) {
    let mut deviations = Deviations::new();
    let result = codec::from_bytes(bytes, &mut DecodeCx::new(Conformance::Tolerant, &mut deviations));
    (result, deviations.into_vec())
}

/// Encodes one segment with the given head number and reference.
pub fn encode<S: Segment>(segment: &S, number: u16, reference: Option<u16>) -> Result<Vec<u8>, EncodeError> {
    codec::to_bytes(segment, number, reference)
}

/// `bytes` decode strictly to `expected`.
pub fn assert_decodes<S: Segment + PartialEq + Debug>(bytes: &[u8], expected: &S) {
    let decoded = decode::<S>(bytes).unwrap_or_else(|error| panic!("{error:?} for {}", show(bytes)));
    assert_eq!(&decoded.segment, expected, "{}", show(bytes));
}

/// `segment` encodes to exactly `expected`.
pub fn assert_encodes<S: Segment>(segment: &S, number: u16, reference: Option<u16>, expected: &[u8]) {
    let bytes = encode(segment, number, reference).unwrap_or_else(|error| panic!("{error:?}"));
    assert_wire_eq(&bytes, expected);
}

/// Canonical bytes survive decode and encode unchanged:
/// `encode(decode(b)) == b` [ARCHITECTURE §17].
pub fn assert_round_trip<S: Segment + Debug>(bytes: &[u8]) {
    let decoded = decode::<S>(bytes).unwrap_or_else(|error| panic!("{error:?} for {}", show(bytes)));
    let encoded = encode(&decoded.segment, decoded.head.number, decoded.head.reference)
        .unwrap_or_else(|error| panic!("{error:?} for {:?}", decoded.segment));
    assert_wire_eq(&encoded, bytes);
}

/// Strict decoding of `bytes` fails with `expected`.
/// Position and cause of a missing or malformed field are left out of
/// the comparison: the tests name the field.
pub fn assert_rejects<S: Segment + Debug>(bytes: &[u8], expected: SegmentError) {
    match decode::<S>(bytes) {
        Ok(decoded) => panic!("accepted {}: {:?}", show(bytes), decoded.segment),
        Err(error) => assert_eq!(without_detail(error), expected, "{}", show(bytes)),
    }
}

/// The error without position and cause.
pub fn without_detail(error: SegmentError) -> SegmentError {
    match error {
        SegmentError::Missing { field, .. } => SegmentError::missing(field),
        SegmentError::Malformed { field, .. } => SegmentError::malformed(field),
        error => error,
    }
}

/// Strict decoding of `bytes` fails because field `field` is missing.
pub fn assert_missing<S: Segment + Debug>(bytes: &[u8], field: &'static str) {
    assert_rejects::<S>(bytes, SegmentError::missing(field));
}

/// Strict decoding of `bytes` fails because field `field` is malformed.
pub fn assert_malformed<S: Segment + Debug>(bytes: &[u8], field: &'static str) {
    assert_rejects::<S>(bytes, SegmentError::malformed(field));
}

/// Encoding `segment` fails with `expected`.
pub fn assert_encode_fails<S: Segment + Debug>(segment: &S, expected: EncodeError) {
    match encode(segment, 3, None) {
        Ok(bytes) => panic!("encoded {segment:?} as {}", show(&bytes)),
        Err(error) => assert_eq!(error, expected),
    }
}

/// `an ..N` from a literal.
pub fn an<const N: usize>(value: &str) -> An<N> {
    An::new(value).unwrap()
}

/// An opaque `an ..N` value the client echoes.
pub fn token<const N: usize>(value: &str) -> Token<N> {
    Token::new(value).unwrap()
}

/// `num ..N`.
pub fn num<const N: usize>(value: u64) -> Num<N> {
    Num::new(value).unwrap()
}

/// A German bank: `280:<code>`.
pub fn kik(code: &str) -> Kik {
    Kik { country: Country::GERMANY, code: Some(an(code)) }
}

/// A segment identifier.
pub fn sid(id: &'static str) -> SegmentId {
    SegmentId::from_static(id)
}

/// A dialog id.
pub fn dialog(id: &str) -> DialogId {
    DialogId::new(id).unwrap()
}

/// A user id.
pub fn user(id: &str) -> UserId {
    UserId::new(id).unwrap()
}

/// A customer id.
pub fn customer(id: &str) -> CustomerId {
    CustomerId::new(id).unwrap()
}

/// A system id.
pub fn system(id: &str) -> SystemId {
    SystemId::new(id).unwrap()
}
