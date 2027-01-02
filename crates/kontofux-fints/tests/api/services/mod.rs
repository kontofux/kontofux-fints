//! The account services as an application uses them, with both drivers:
//! electronic statements and their acknowledgement, the statement overview
//! [Messages C.2.1.1.3, C.2.1.1.4, C.2.5, C.9.4], the PIN [PINTAN C.1,
//! C.2] and the TAN media [PINTAN C.3].

mod media;
mod pin;
mod spent_pin;
mod statements;

use kontofux_fints::Error;
use kontofux_fints::error::NotOffered;
use kontofux_fints::types::TanMediumName;

/// A TAN medium name.
pub fn medium(name: &str) -> TanMediumName {
    TanMediumName::new(name).unwrap()
}

/// Asserts that `result` is a refusal before sending: a `NotOffered`
/// error about `segment`, of the kind `matches` accepts.
pub fn assert_refused<T: std::fmt::Debug>(result: Result<T, Error>, segment: &str, matches: fn(&NotOffered) -> bool) {
    match result {
        Err(Error::NotOffered(unsupported)) => {
            let named = match &unsupported {
                NotOffered::Transaction { segment } | NotOffered::NotPermitted { segment } => Some(segment),
                NotOffered::NotAllowed { segment, .. } => Some(segment),
                _ => None,
            };
            assert_eq!(named.map(|named| named.as_str()), Some(segment), "{unsupported:?}");
            assert!(matches(&unsupported), "{unsupported:?}");
        }
        other => panic!("expected a refusal about {segment}, got {other:?}"),
    }
}
