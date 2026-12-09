//! Passive wire-level tracing.
//!
//! The library has no logging facade and no global logger: diagnostics are
//! data in replies and errors. For wire traces a driver accepts a
//! [`TraceSink`]. A sink observes and cannot influence the protocol, which is
//! why it does not violate the "no callbacks" rule
//! (docs/ARCHITECTURE.md §15.3).

/// How much a driver reports to its [`TraceSink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[non_exhaustive]
pub enum TraceLevel {
    /// Nothing.
    #[default]
    Off,
    /// Direction and size of each message.
    Structure,
    /// Additionally the message, rendered through the segment schema with
    /// secrets removed, personal fields replaced by `<personal>` and free
    /// text shown as its length, except return texts, TAN method names and
    /// the bank's name. The application's registration number shows as
    /// `ProductId(<redacted>)`. A segment the library does not decode is shown by
    /// its structure: codes (at most four digits, `J`/`N`) in clear, every
    /// other value by kind and length; so are the code-like parameters of
    /// return codes (the methods of 3920).
    ///
    /// **Still personal data**: some banks put personal data into return
    /// texts (the payee name of a payee check, an amount, an IBAN). Keep a
    /// redacted trace like the account data it is about, and delete it when
    /// it is no longer needed. It never holds the PIN or a TAN.
    Redacted,
    /// The message exactly as transmitted, **including the PIN and TANs**.
    /// Only for a developer's own account. The library erases its rendering
    /// after the sink's `record` returns; a copy the sink makes is the
    /// application's to erase.
    #[cfg(feature = "unredacted-trace")]
    Full,
}

/// The direction of a traced message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// From the customer system to the bank.
    Sent,
    /// From the bank to the customer system.
    Received,
}

/// One traced message.
#[derive(Debug, Clone, Copy)]
pub struct TraceEvent<'a> {
    direction: Direction,
    len: usize,
    rendering: Option<&'a str>,
}

impl<'a> TraceEvent<'a> {
    pub(crate) fn new(direction: Direction, len: usize, rendering: Option<&'a str>) -> Self {
        Self { direction, len, rendering }
    }

    /// Whether the message was sent or received.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// The size of the message in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the message is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The rendered message, at [`TraceLevel::Redacted`] and above: the
    /// rendering of `v3::message::render`, one line per segment with
    /// secrets removed and personal fields replaced. With
    /// `TraceLevel::Full` (feature `unredacted-trace`) the message as sent,
    /// read as ISO 8859-1.
    pub fn rendering(&self) -> Option<&'a str> {
        self.rendering
    }
}

/// Receives trace events from a driver.
pub trait TraceSink {
    /// Called once per message sent or received. Must not block for long: it
    /// runs inside the driver's request.
    fn record(&mut self, event: &TraceEvent<'_>);
}
