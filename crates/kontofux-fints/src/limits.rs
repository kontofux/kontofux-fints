//! Bounds on everything a bank, or stored data, can make the library do.
//!
//! Every decoder checks counts and lengths against [`Limits`] *before* it
//! allocates, and every loop a bank can influence (touchdown pages, decoupled
//! status requests) has a bound (docs/ARCHITECTURE.md §4, §15.1).

use std::fmt;

/// Bounds for decoding untrusted input and for bank-driven repetition.
///
/// [`Limits::default`] suits real banks. Start from it and change single
/// bounds with the `with_*` methods; each bound has a getter of its name.
///
/// ```
/// use kontofux_fints::limits::Limits;
///
/// let limits = Limits::default().with_max_pages(50);
/// assert_eq!(limits.max_pages(), 50);
/// assert_eq!(limits.max_segments(), Limits::default().max_segments());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// See [`Limits::max_message_len`].
    pub(crate) max_message_len: usize,
    /// See [`Limits::max_segments`].
    pub(crate) max_segments: usize,
    /// See [`Limits::max_elements`].
    pub(crate) max_elements: usize,
    /// See [`Limits::max_binary_len`].
    pub(crate) max_binary_len: usize,
    /// See [`Limits::max_pages`].
    pub(crate) max_pages: u32,
    /// See [`Limits::max_order_records`].
    pub(crate) max_order_records: usize,
    /// See [`Limits::max_deviations`].
    pub(crate) max_deviations: usize,
}

impl Default for Limits {
    fn default() -> Self {
        const MESSAGE: usize = 16 * 1024 * 1024;
        Self {
            max_message_len: MESSAGE,
            max_segments: 4_096,
            max_elements: 1_000_000,
            max_binary_len: MESSAGE,
            max_pages: 1_000,
            max_order_records: 32,
            max_deviations: 1_000,
        }
    }
}

impl Limits {
    /// Largest accepted message in bytes. Default: 16 MiB.
    pub fn max_message_len(&self) -> usize {
        self.max_message_len
    }

    /// Sets [`Limits::max_message_len`].
    #[must_use]
    pub fn with_max_message_len(mut self, max_message_len: usize) -> Self {
        self.max_message_len = max_message_len;
        self
    }

    /// Largest accepted number of segments in one message. Default: 4 096.
    pub fn max_segments(&self) -> usize {
        self.max_segments
    }

    /// Sets [`Limits::max_segments`].
    #[must_use]
    pub fn with_max_segments(mut self, max_segments: usize) -> Self {
        self.max_segments = max_segments;
        self
    }

    /// Largest accepted number of data elements in one message. Default: 1 000 000.
    pub fn max_elements(&self) -> usize {
        self.max_elements
    }

    /// Sets [`Limits::max_elements`].
    #[must_use]
    pub fn with_max_elements(mut self, max_elements: usize) -> Self {
        self.max_elements = max_elements;
        self
    }

    /// Largest accepted binary data element in bytes. Default: 16 MiB.
    pub fn max_binary_len(&self) -> usize {
        self.max_binary_len
    }

    /// Sets [`Limits::max_binary_len`].
    #[must_use]
    pub fn with_max_binary_len(mut self, max_binary_len: usize) -> Self {
        self.max_binary_len = max_binary_len;
        self
    }

    /// Largest number of requests one paged operation may send. Default: 1 000.
    pub fn max_pages(&self) -> u32 {
        self.max_pages
    }

    /// Sets [`Limits::max_pages`].
    #[must_use]
    pub fn with_max_pages(mut self, max_pages: u32) -> Self {
        self.max_pages = max_pages;
        self
    }

    /// Largest number of orders the record of an access keeps for the
    /// application: accepted orders not acknowledged yet and orders in doubt
    /// not resolved yet, together. At the limit a new order is refused
    /// before anything is sent ([`Error::OrdersUnsettled`](crate::Error::OrdersUnsettled));
    /// the record never drops one. Default: 32.
    pub fn max_order_records(&self) -> usize {
        self.max_order_records
    }

    /// Sets [`Limits::max_order_records`].
    #[must_use]
    pub fn with_max_order_records(mut self, max_order_records: usize) -> Self {
        self.max_order_records = max_order_records;
        self
    }

    /// Largest number of deviations from the standard recorded for one
    /// message (`compat::Deviations`); one more makes
    /// the message unreadable. Default: 1 000.
    pub fn max_deviations(&self) -> usize {
        self.max_deviations
    }

    /// Sets [`Limits::max_deviations`].
    #[must_use]
    pub fn with_max_deviations(mut self, max_deviations: usize) -> Self {
        self.max_deviations = max_deviations;
        self
    }
}

/// Which bound was hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitKind {
    /// [`Limits::max_message_len`].
    MessageLen,
    /// [`Limits::max_segments`].
    Segments,
    /// [`Limits::max_elements`].
    Elements,
    /// [`Limits::max_binary_len`].
    BinaryLen,
    /// [`Limits::max_pages`].
    Pages,
    /// The bank's maximum number of decoupled status requests (PINTAN D).
    Polls,
    /// The size the application allowed for a collected payload.
    PayloadLen,
    /// The size of a persisted state or challenge.
    StateLen,
    /// The number of sections in a persisted state or challenge.
    StateSections,
    /// [`Limits::max_deviations`].
    Deviations,
    /// The bank's largest message ("Maximale Nachrichtengröße" of `HIBPA`,
    /// Formals D.2): a request beyond it is refused before sending.
    BankMessageLen,
}

/// A bound was hit. Nothing beyond the bound was allocated or sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitExceeded {
    kind: LimitKind,
    max: u64,
}

impl LimitExceeded {
    /// Reports that `kind`, whose bound is `max`, was exceeded.
    pub fn new(kind: LimitKind, max: u64) -> Self {
        Self { kind, max }
    }

    /// Which bound was hit.
    pub fn kind(&self) -> LimitKind {
        self.kind
    }

    /// The bound that was in effect.
    pub fn max(&self) -> u64 {
        self.max
    }
}

impl fmt::Display for LimitExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "limit exceeded: {:?} (maximum {})", self.kind, self.max)
    }
}

impl std::error::Error for LimitExceeded {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_documented_ones() {
        let limits = Limits::default();
        assert_eq!(limits.max_message_len, 16 * 1024 * 1024);
        assert_eq!(limits.max_segments, 4_096);
        assert_eq!(limits.max_elements, 1_000_000);
        assert_eq!(limits.max_binary_len, limits.max_message_len);
        assert_eq!(limits.max_pages, 1_000);
        assert_eq!(limits.max_deviations, 1_000);
    }
}
