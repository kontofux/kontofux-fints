//! A clock and entropy sources that give the same values in every run.
//!
//! The engine has no clock and no randomness of its own: the drivers take a
//! `Clock` and an `Entropy` (`Access::builder(..).clock(..).entropy(..)`).
//! With these, the timestamps and security references in every request are
//! the same in every run, so golden exchanges can compare exact bytes and a
//! [`crate::script::ScriptedTransport`] can expect exact requests.

use kontofux_fints::env::{Clock, Entropy, EntropyError};
use kontofux_fints::types::{Date, Time, Timestamp};

/// A clock that always tells the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock(Timestamp);

impl FixedClock {
    /// A clock that stands at `now`.
    pub fn at(now: Timestamp) -> Self {
        Self(now)
    }
}

impl Default for FixedClock {
    /// 2026-01-02 10:00:00, the time of every fixture.
    fn default() -> Self {
        Self(crate::fixtures::now())
    }
}

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

/// Entropy that counts: byte `n` of the output stream is `n mod 256`,
/// continued across calls. The same in every run, so golden exchanges can
/// compare exact bytes.
///
/// **Never outside tests.** It breaks the contract of
/// `kontofux_fints::env::Entropy` (a cryptographically secure generator) on
/// purpose: every value it gives is known in advance, so control references
/// and signature salts made with it are predictable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InsecureCountingEntropy {
    next: u8,
}

impl InsecureCountingEntropy {
    /// Starts the stream at `first` instead of 0, for a second access in one
    /// test that must not repeat the first one's values.
    pub fn starting_at(first: u8) -> Self {
        Self { next: first }
    }
}

impl Entropy for InsecureCountingEntropy {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
        for byte in buffer {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

/// Entropy that fails, to test what a driver does without any.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FailingEntropy;

impl Entropy for FailingEntropy {
    fn fill(&mut self, _buffer: &mut [u8]) -> Result<(), EntropyError> {
        Err(EntropyError)
    }
}

/// Builds the timestamp of a fixed clock from its parts.
///
/// # Errors
///
/// An invalid date or time.
pub fn timestamp(
    (year, month, day): (u16, u8, u8),
    (hour, minute, second): (u8, u8, u8),
) -> Result<Timestamp, kontofux_fints::types::InvalidValue> {
    Ok(Timestamp::new(Date::new(year, month, day)?, Time::new(hour, minute, second)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counting_entropy_continues_across_calls() {
        let mut entropy = InsecureCountingEntropy::starting_at(254);
        let (mut first, mut second) = ([0; 2], [0; 2]);
        entropy.fill(&mut first).unwrap();
        entropy.fill(&mut second).unwrap();
        assert_eq!((first, second), ([254, 255], [0, 1]));
    }

    #[test]
    fn the_fixed_clock_never_moves() {
        let clock = FixedClock::at(timestamp((2026, 3, 4), (5, 6, 7)).unwrap());
        assert_eq!(clock.now(), clock.now());
        assert_eq!(clock.now().date(), Date::new(2026, 3, 4).unwrap());
    }

    #[test]
    fn failing_entropy_fails() {
        assert_eq!(FailingEntropy.fill(&mut [0; 4]), Err(EntropyError));
    }
}
