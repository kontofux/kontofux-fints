//! The outside world the protocol engine needs: the time and entropy.
//!
//! The engine has no clock and no random number generator of its own. Both
//! are passed into every engine call (as `Env`, tier 2), which makes
//! dialogs deterministic in tests and lets the engine run where neither
//! exists (docs/ARCHITECTURE.md §7). An application gives an access a
//! [`Clock`] and an [`Entropy`] source, or takes the defaults.

mod call;
mod german;

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::types::{Date, Time, Timestamp};

#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
pub use self::call::Env;
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use self::call::Env;

/// Tells the time for the signature head of a message.
///
/// The timestamp is documentary: banks do not process it (Formals B.3.5).
pub trait Clock {
    /// The current date and time.
    fn now(&self) -> Timestamp;
}

/// A cryptographically secure random number generator.
///
/// # Contract for implementors
///
/// The bytes must be unpredictable to anybody but the generator: the
/// operating system's generator ([`OsEntropy`], feature `getrandom`) or a
/// generator seeded from it that is a CSPRNG (ChaCha20, HMAC-DRBG). A
/// counting, constant or seeded-for-reproducibility source is for tests
/// only: never use one outside tests.
///
/// It supplies the control reference of every signed message (PINTAN B.9.1,
/// HBCI B.5.1), the salt of each RAH-10 signature (RSASSA-PSS, HBCI B.1.5)
/// and values an application derives from an access that must not repeat
/// (`Access::fill_random`). Long-term keys and session keys never come from
/// it: key generation takes the operating system's randomness
/// unconditionally, and a session key comes from
/// `rah::Cryptography::new_session_key`.
pub trait Entropy {
    /// Fills `buffer` completely or fails without a partial result.
    ///
    /// # Errors
    ///
    /// [`EntropyError`] if no random bytes can be had; the caller then refuses to seal a message
    /// instead of using predictable bytes.
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError>;
}

/// The entropy source could not deliver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntropyError;

impl fmt::Display for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no entropy available")
    }
}

impl std::error::Error for EntropyError {}

/// The system clock, in German civil time (Europe/Berlin: CET, CEST from
/// the last Sunday of March to the last Sunday of October), the time zone
/// of the banks: "today" for an execution date, the bank's retention period
/// and the documents' creation time is the bank's today, also between
/// midnight and 01:00/02:00 German time, when UTC is still yesterday. No
/// time-zone database is needed: the rule is fixed by Directive 2000/84/EC.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    /// Falls back to [`Timestamp::EPOCH`] if the system clock is unusable.
    fn now(&self) -> Timestamp {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| german::local_seconds(elapsed.as_secs()))
            .and_then(timestamp_from_unix)
            .unwrap_or(Timestamp::EPOCH)
    }
}

/// Converts seconds since 1970-01-01 00:00:00 UTC into a civil timestamp.
/// `None` beyond the year 9999.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "`day_of_era` is below 146 097 and `era` below 2^64 / 146 097, so no term overflows; `shifted` is checked"
)]
fn timestamp_from_unix(seconds: u64) -> Option<Timestamp> {
    let days = seconds / 86_400;
    let second_of_day = seconds % 86_400;
    // Days-to-civil conversion for the proleptic Gregorian calendar, with the
    // year starting in March so that the leap day is the last day.
    let shifted = days.checked_add(719_468)?;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let date = Date::new(u16::try_from(year).ok()?, u8::try_from(month).ok()?, u8::try_from(day).ok()?).ok()?;
    let time = Time::new(
        u8::try_from(second_of_day / 3_600).ok()?,
        u8::try_from(second_of_day % 3_600 / 60).ok()?,
        u8::try_from(second_of_day % 60).ok()?,
    )
    .ok()?;
    Some(Timestamp::new(date, time))
}

/// The operating system's random number generator.
#[cfg(feature = "getrandom")]
#[derive(Debug, Clone, Copy, Default)]
pub struct OsEntropy;

#[cfg(feature = "getrandom")]
impl Entropy for OsEntropy {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
        getrandom::fill(buffer).map_err(|_| EntropyError)
    }
}

/// The entropy source of an access builder that was given none
/// (`AccessBuilder::entropy` not called).
///
/// With the `getrandom` feature such a builder finishes with [`OsEntropy`];
/// without it, it cannot be finished at all: forgetting the entropy source
/// is a compile error, not a failure at the first signed message.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unset;

/// The entropy source an application gave an access builder
/// (`AccessBuilder::entropy`).
pub struct Set(Box<dyn Entropy + Send>);

impl Set {
    pub(crate) fn new(entropy: impl Entropy + Send + 'static) -> Self {
        Self(Box::new(entropy))
    }
}

impl fmt::Debug for Set {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Set")
    }
}

/// The entropy choices an access builder can be finished with: [`Set`]
/// always, [`Unset`] with the feature `getrandom` (an added implementation,
/// so the feature stays additive).
pub trait EntropyChoice: choice::Source {}

impl EntropyChoice for Set {}

#[cfg(feature = "getrandom")]
impl EntropyChoice for Unset {}

pub(crate) mod choice {
    use super::{Entropy, Set};

    /// The entropy source a choice stands for. Unnameable outside the
    /// crate, so [`super::EntropyChoice`] is sealed.
    pub trait Source {
        /// The source the access uses.
        fn into_source(self) -> Box<dyn Entropy + Send>;
    }

    impl Source for Set {
        fn into_source(self) -> Box<dyn Entropy + Send> {
            self.0
        }
    }

    #[cfg(feature = "getrandom")]
    impl Source for super::Unset {
        fn into_source(self) -> Box<dyn Entropy + Send> {
            Box::new(super::OsEntropy)
        }
    }
}

/// Entropy sources for the crate's own unit tests. Never outside tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::{Entropy, EntropyError};

    /// Fails every request.
    pub(crate) struct Failing;

    impl Entropy for Failing {
        fn fill(&mut self, _buffer: &mut [u8]) -> Result<(), EntropyError> {
            Err(EntropyError)
        }
    }

    /// Byte `n` of the stream is `n mod 256`. Insecure by design.
    #[derive(Default)]
    pub(crate) struct Counting(u8);

    impl Entropy for Counting {
        fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
            for byte in buffer {
                *byte = self.0;
                self.0 = self.0.wrapping_add(1);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn civil(seconds: u64) -> String {
        let timestamp = timestamp_from_unix(seconds).unwrap();
        format!("{} {}", timestamp.date(), timestamp.time())
    }

    #[test]
    fn unix_seconds_convert_to_civil_time() {
        assert_eq!(civil(0), "1970-01-01 00:00:00");
        assert_eq!(civil(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(civil(951_868_799), "2000-02-29 23:59:59");
        assert_eq!(civil(1_700_000_000), "2023-11-14 22:13:20");
        assert_eq!(civil(4_102_444_800), "2100-01-01 00:00:00");
    }

    #[test]
    fn times_beyond_the_supported_years_are_refused() {
        assert_eq!(civil(253_402_300_799), "9999-12-31 23:59:59");
        assert!(timestamp_from_unix(253_402_300_800).is_none());
        assert!(timestamp_from_unix(u64::MAX).is_none());
    }

    #[test]
    fn the_system_clock_tells_a_plausible_time() {
        assert!(SystemClock.now().date().year() >= 2026);
    }

    #[cfg(feature = "getrandom")]
    #[test]
    fn os_entropy_fills_the_buffer() {
        let mut buffer = [0u8; 32];
        OsEntropy.fill(&mut buffer).unwrap();
        assert_ne!(buffer, [0u8; 32]);
    }

    struct Constant;

    impl Entropy for Constant {
        fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
            buffer.fill(7);
            Ok(())
        }
    }

    #[test]
    fn a_set_choice_hands_over_the_given_source() {
        use choice::Source;
        let mut source = Set::new(Constant).into_source();
        let mut buffer = [0u8; 3];
        source.fill(&mut buffer).unwrap();
        assert_eq!(buffer, [7; 3]);
    }

    #[cfg(feature = "getrandom")]
    #[test]
    fn an_unset_choice_is_the_operating_system() {
        use choice::Source;
        let mut buffer = [0u8; 32];
        Unset.into_source().fill(&mut buffer).unwrap();
        assert_ne!(buffer, [0u8; 32]);
    }
}
