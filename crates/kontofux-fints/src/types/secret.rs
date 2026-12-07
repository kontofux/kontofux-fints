//! Secrets the user types: PIN and TAN.

use std::fmt;

use zeroize::Zeroize;

/// Compares two byte strings in time that depends on their lengths only:
/// every byte is visited, differences are accumulated without branching,
/// and the result is hidden from the optimiser before it is inspected.
fn constant_time_eq(secret: &[u8], candidate: &[u8]) -> bool {
    let len = secret.len().max(candidate.len());
    let mut difference = secret.len() ^ candidate.len();
    for index in 0..len {
        let left = secret.get(index).copied().unwrap_or(0);
        let right = candidate.get(index).copied().unwrap_or(0);
        difference |= usize::from(left ^ right);
    }
    std::hint::black_box(difference) == 0
}

/// Defines a secret string: erased on drop, never printed, not cloneable.
macro_rules! secret {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        pub struct $name(String);

        impl $name {
            /// Takes ownership of the secret. The caller should not keep
            /// another copy of it.
            pub fn new(value: String) -> Self {
                Self(value)
            }

            /// The secret, for the segment codec that writes it into a message.
            pub(crate) fn expose(&self) -> &str {
                &self.0
            }

            /// Whether `candidate` is this secret, compared in constant time:
            /// how long the comparison takes depends on the lengths only,
            /// never on where the first difference is. For whoever has to
            /// check a secret (a test bank); the library itself never does.
            pub fn matches(&self, candidate: &str) -> bool {
                constant_time_eq(self.0.as_bytes(), candidate.as_bytes())
            }
        }

        impl Drop for $name {
            fn drop(&mut self) {
                self.0.zeroize();
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(***)"))
            }
        }
    };
}

secret!(
    /// The user's PIN (or online-banking password).
    ///
    /// Its memory is erased when the value is dropped, `Debug` prints
    /// `Pin(***)`, and there is no `Display`, `Clone` or public accessor. The
    /// library borrows a `Pin` per call and never stores it in a dialog, in
    /// the persisted state or in a continuation (docs/ARCHITECTURE.md §15.1).
    Pin
);
secret!(
    /// A transaction authentication number entered by the user.
    ///
    /// Handled like [`Pin`]: erased on drop, never printed, never persisted.
    Tan
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_never_printed() {
        let pin = Pin::new("12345".to_owned());
        assert_eq!(format!("{pin:?}"), "Pin(***)");
        assert_eq!(pin.expose(), "12345");
        assert_eq!(format!("{:?}", Tan::new("987654".to_owned())), "Tan(***)");
    }

    #[test]
    fn a_secret_matches_exactly_itself() {
        let pin = Pin::new("12345".to_owned());
        assert!(pin.matches("12345"));
        for other in ["", "1234", "123456", "12346", "02345", "12345 "] {
            assert!(!pin.matches(other), "{other:?}");
        }
        assert!(Tan::new(String::new()).matches(""));
        assert!(!Tan::new("987654".to_owned()).matches("987655"));
    }
}
