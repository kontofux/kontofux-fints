//! A result that is not all the bank holds: the facade turns
//! it into [`Error::Incomplete`](super::Error::Incomplete) by default, so
//! that an application cannot present it as complete, and keeps what was
//! read inside the error.

use std::any::Any;
use std::fmt;

use kontofux_fints::feedback::{Diagnostic, Reply};

/// Why a result is incomplete.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Gap {
    /// The bank listed entries the library could not read or represent
    /// (an account without IBAN, a schedule outside the standard, a standing
    /// order or scheduled transfer in a segment version it does not know),
    /// and left them out.
    EntriesLeftOut {
        /// How many.
        count: u32,
    },
    /// The bank cut its answer without a point to continue from, or says of
    /// a list of standing orders or scheduled transfers that it is not all:
    /// the rest cannot be requested.
    CutWithoutContinuation,
    /// Entries of a statement could not be read (an amount that is no
    /// amount); the statement's entries do not add up to its balances.
    UnreadableEntries {
        /// How many, over all statements.
        count: usize,
    },
    /// The statements contradict themselves: an opening balance plus the
    /// booked entries is not the closing balance, or sums or counts disagree
    /// with the entries. An entry may be missing or misread; the
    /// diagnostics name where ([`DiagnosticKind::Inconsistent`](kontofux_fints_formats::DiagnosticKind::Inconsistent)).
    Inconsistent {
        /// How many contradictions, over all statements.
        count: usize,
    },
    /// Another gap the protocol library reported.
    Other,
}

/// What was read of an incomplete result, and why it is incomplete.
pub struct Incomplete {
    gaps: Vec<Gap>,
    partial: Box<dyn Any + Send + Sync>,
}

impl Incomplete {
    /// `partial` with its `gaps`.
    pub(crate) fn new<V: Send + Sync + 'static>(gaps: Vec<Gap>, partial: Reply<V>) -> Self {
        Self { gaps, partial: Box::new(partial) }
    }

    /// Why the result is incomplete.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// What was read, as the call that failed would have returned it: `V`
    /// is that call's value type (for example
    /// [`Transactions`](crate::Transactions) for `transactions`). `None`
    /// for another type.
    pub fn partial<V: 'static>(&self) -> Option<&Reply<V>> {
        self.partial.downcast_ref()
    }

    /// Takes what was read out of the error, as [`Incomplete::partial`];
    /// the error back for another type.
    ///
    /// # Errors
    ///
    /// `self`, unchanged, if `V` is not the value type of the call.
    pub fn into_partial<V: 'static>(self) -> Result<Reply<V>, Self> {
        let Self { gaps, partial } = self;
        partial.downcast().map(|reply| *reply).map_err(|partial| Self { gaps, partial })
    }
}

/// The gaps the protocol library reported in `diagnostics`.
pub(crate) fn reported(diagnostics: &[Diagnostic]) -> Vec<Gap> {
    use kontofux_fints::feedback::Incomplete as Reported;
    diagnostics
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            Diagnostic::Incomplete(Reported::EntriesLeftOut { count, .. }) => {
                Some(Gap::EntriesLeftOut { count: *count })
            }
            Diagnostic::Incomplete(Reported::CutWithoutContinuation) => Some(Gap::CutWithoutContinuation),
            Diagnostic::Incomplete(_) => Some(Gap::Other),
            _ => None,
        })
        .collect()
}

impl fmt::Debug for Incomplete {
    /// The gaps only: what was read is the user's data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Incomplete").field("gaps", &self.gaps).finish_non_exhaustive()
    }
}

impl fmt::Display for Incomplete {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the result is incomplete")?;
        for gap in &self.gaps {
            match gap {
                Gap::EntriesLeftOut { count } => write!(f, "; {count} entries left out")?,
                Gap::CutWithoutContinuation => f.write_str("; the bank cut its answer")?,
                Gap::UnreadableEntries { count } => write!(f, "; {count} entries unreadable")?,
                Gap::Inconsistent { count } => write!(f, "; {count} contradictions in the statements")?,
                Gap::Other => f.write_str("; the bank's data has a gap")?,
            }
        }
        Ok(())
    }
}
