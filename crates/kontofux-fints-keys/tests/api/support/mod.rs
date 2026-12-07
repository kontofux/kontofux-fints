//! What every test needs: both drivers behind one interface, the synthetic
//! keys, a mock bank with RAH-10, and a key file ready for use.

pub mod driver;
pub mod fixtures;

pub use self::driver::{Async, Blocking, Flavour, KeyDriver};

/// Runs each named generic test `fn name<F: Flavour>()` once per driver,
/// as `name::blocking` and `name::client`.
macro_rules! both_drivers {
    ($($test:ident),+ $(,)?) => {
        $(
            mod $test {
                #[test]
                fn blocking() {
                    super::$test::<$crate::support::Blocking>();
                }

                #[test]
                fn client() {
                    super::$test::<$crate::support::Async>();
                }
            }
        )+
    };
}
