//! The SWIFT fragments of the pages of a depot statement (MT 535) or of
//! depot transactions (MT 536), joined under the facade's size bound: a
//! bank may cut a message anywhere [Messages C.4.3].

use kontofux_fints::op::{Collector, Payload};
use kontofux_fints_formats::{Diagnostic, Limits, Read, ReadError};

use crate::error::Error;

/// The fragments so far, and the bounds of the reader.
pub(super) struct Swift {
    collector: Collector,
    limits: Limits,
}

impl Swift {
    pub(super) fn new(limits: Limits) -> Self {
        Self { collector: Collector::new(limits.max_len), limits }
    }

    /// Appends a page's fragment, if it has one.
    pub(super) fn push(&mut self, fragment: Option<Payload>) -> Result<(), Error> {
        match fragment {
            Some(fragment) => Ok(self.collector.push(fragment)?),
            None => Ok(()),
        }
    }

    /// Reads the joined document with `read`; nothing collected is nothing
    /// read. Diagnostics the reader did not keep are not lost from sight:
    /// unreadable items are recorded in the statements themselves.
    pub(super) fn read<V: Default>(
        self,
        read: impl FnOnce(&[u8], &Limits) -> Result<Read<V>, ReadError>,
    ) -> Result<(V, Vec<Diagnostic>), Error> {
        let Some(document) = self.collector.finish() else { return Ok((V::default(), Vec::new())) };
        let read = read(document.bytes(), &self.limits)?;
        Ok((read.value, read.diagnostics))
    }
}
