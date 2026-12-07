//! [ARCHITECTURE §4, §15.1] every count and length is checked against
//! `Limits` before anything is allocated.

use kontofux_fints::limits::{LimitKind, Limits};
use kontofux_fints::v3::wire::WireError;

use crate::support::wire::parse_with;

fn limits(set: impl FnOnce(Limits) -> Limits) -> Limits {
    set(Limits::default())
}

fn exceeded(input: &[u8], limits: &Limits) -> Option<(LimitKind, u64)> {
    match parse_with(input, limits) {
        Err(WireError::Limit(limit)) => Some((limit.kind(), limit.max())),
        _ => None,
    }
}

#[test]
fn a_message_longer_than_the_limit_is_refused() {
    let limits = limits(|limits| limits.with_max_message_len(10));
    assert_eq!(exceeded(b"HKXYZ:1:1+abc'", &limits), Some((LimitKind::MessageLen, 10)));
}

#[test]
fn more_segments_than_the_limit_are_refused() {
    let limits = limits(|limits| limits.with_max_segments(2));
    assert_eq!(exceeded(b"HKAAA:1:1'HKBBB:2:1'HKCCC:3:1'", &limits), Some((LimitKind::Segments, 2)));
}

#[test]
fn more_elements_than_the_limit_are_refused() {
    let limits = limits(|limits| limits.with_max_elements(5));
    assert_eq!(exceeded(b"HKXYZ:1:1+a+b+c+d+e+f+g+h'", &limits), Some((LimitKind::Elements, 5)));
}

#[test]
fn binary_data_longer_than_the_limit_is_refused() {
    let limits = limits(|limits| limits.with_max_binary_len(4));
    assert_eq!(exceeded(b"HKXYZ:1:1+@5@abcde'", &limits), Some((LimitKind::BinaryLen, 4)));
}

#[test]
fn values_at_the_limits_are_accepted() {
    let limits = limits(|limits| limits.with_max_message_len(20).with_max_binary_len(5).with_max_segments(1));
    assert!(parse_with(b"HKXYZ:1:1+@5@abcde'", &limits).is_ok());
}
