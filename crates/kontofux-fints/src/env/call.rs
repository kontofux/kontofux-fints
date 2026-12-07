//! The clock reading and entropy source of one engine call.

use std::fmt;

use super::Entropy;
use crate::types::Timestamp;

/// **Unstable:** not covered by semver (docs/API.md §2).
///
/// What one engine call may know about the outside world.
#[non_exhaustive]
pub struct Env<'a> {
    /// The time to write into messages built by this call.
    pub now: Timestamp,
    /// The entropy source for this call.
    pub entropy: &'a mut dyn Entropy,
}

impl<'a> Env<'a> {
    /// Bundles a timestamp and an entropy source.
    pub fn new(now: Timestamp, entropy: &'a mut dyn Entropy) -> Self {
        Self { now, entropy }
    }
}

impl fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Env").field("now", &self.now).finish_non_exhaustive()
    }
}
