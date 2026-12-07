//! Tests of the table macros.

use crate::compat::{Conformance, Deviation, DeviationKind, Deviations, Location};
use crate::types::SegmentId;
use crate::v3::segment::codec;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::{DecodeCx, EncodeError, Role, Segment, SegmentError};

crate::group! {
    /// A group for the tests of the macros.
    #[derive(Clone, PartialEq)]
    struct Pair {
        left: An<5> [M],
        right: Option<Num<3>> [O nonzero],
    }
}

crate::group! {
    /// A group with a nested group.
    #[derive(Clone, PartialEq)]
    struct Wrapper {
        pair: Option<Pair> [O],
        tail: An<5> [M],
    }
}

crate::segment! {
    /// A segment for the tests of the macros.
    struct Sample: "HKXMP" version 3, Request {
        flag: bool [M],
        pin: An<10> [M secret],
        name: Option<An<20>> [O personal],
        pairs: Vec<Pair> [O *2],
        nested: Option<Wrapper> [O],
        last: Option<Num<3>> [O],
    }
}

fn decode(bytes: &[u8]) -> Result<Sample, SegmentError> {
    let mut deviations = Deviations::new();
    codec::from_bytes(bytes, &mut DecodeCx::new(Conformance::Strict, &mut deviations)).map(|decoded| decoded.segment)
}

fn sample() -> Sample {
    Sample {
        flag: true,
        pin: An::new("12345").unwrap(),
        name: Some(An::new("Erika").unwrap()),
        pairs: vec![],
        nested: None,
        last: None,
    }
}

fn pair(left: &str, right: Option<u64>) -> Pair {
    Pair { left: An::new(left).unwrap(), right: right.map(|right| Num::new(right).unwrap()) }
}

#[test]
fn the_macro_generates_constants_and_a_redacting_debug() {
    let sample = sample();
    assert_eq!((Sample::ID, Sample::VERSION, Sample::ROLE), (SegmentId::from_static("HKXMP"), 3, Role::Request));
    let debug = format!("{sample:?}");
    assert!(debug.starts_with(r#"Sample { flag: true, pin: "<secret>", name: "<personal>", pairs: []"#), "{debug}");
    assert_eq!(sample.clone(), sample);
}

#[test]
fn a_bounded_repetition_keeps_the_positions_after_it() {
    let segment = Sample { pairs: vec![pair("a", None)], last: Some(Num::new(7).unwrap()), ..sample() };
    let bytes = codec::to_bytes(&segment, 2, None).unwrap();
    assert_eq!(bytes, b"HKXMP:2:3+J+12345+Erika+a+++7'");
    assert_eq!(decode(&bytes), Ok(segment));
}

#[test]
fn a_nested_group_is_written_without_shortening() {
    let segment =
        Sample { nested: Some(Wrapper { pair: Some(pair("x", None)), tail: An::new("t").unwrap() }), ..sample() };
    let bytes = codec::to_bytes(&segment, 2, None).unwrap();
    assert_eq!(bytes, b"HKXMP:2:3+J+12345+Erika+++x::t'");
    assert_eq!(decode(&bytes), Ok(segment));
    let absent = Wrapper { pair: None, tail: An::new("t").unwrap() };
    let bytes = codec::to_bytes(&Sample { nested: Some(absent), ..sample() }, 2, None).unwrap();
    assert_eq!(bytes, b"HKXMP:2:3+J+12345+Erika+++::t'");
}

#[test]
fn rules_and_errors_of_a_group_carry_the_segment_field() {
    assert!(matches!(decode(b"HKXMP:2:3+J+1++:5'"), Err(SegmentError::Missing { field: "pairs", .. })));
    assert!(matches!(decode(b"HKXMP:2:3+J+1++a:0'"), Err(SegmentError::Malformed { field: "pairs", .. })));
    assert!(matches!(decode(b"HKXMP:2:3+J+1++a:1:2'"), Err(SegmentError::Malformed { field: "pairs", .. })));
    let zero = Sample { pairs: vec![pair("a", Some(0))], ..sample() };
    assert_eq!(codec::to_bytes(&zero, 2, None), Err(EncodeError::Invalid { field: "pairs" }));
}

#[test]
fn elements_beyond_the_table_are_refused() {
    assert_eq!(decode(b"HKXMP:2:3+J+1+++++7+8'"), Err(SegmentError::Excess { element: 9 }));
    assert!(matches!(decode(b"HKXMP:2:3+J+1+a:b'"), Err(SegmentError::Malformed { field: "name", .. })));
}

#[test]
fn deviations_are_recorded_or_refused_by_mode() {
    let deviation = Deviation::new(DeviationKind::LengthExceeded, Location::default());
    let mut found = Deviations::new();
    DecodeCx::new(Conformance::Tolerant, &mut found).deviation(deviation.clone()).unwrap();
    assert_eq!(found.as_slice(), std::slice::from_ref(&deviation));

    let mut found = Deviations::new();
    let refused = DecodeCx::new(Conformance::Strict, &mut found).deviation(deviation.clone());
    assert_eq!(refused, Err(SegmentError::Deviation(deviation)));
    assert!(found.is_empty());
}
