//! The rule markers of table rows: `nonzero`, `range(low..=high)`,
//! `truncate` and `tolerated`.

use super::super::SegmentError;
use super::super::element::{An, Num};
use super::Reader;
use crate::compat::DeviationKind;

/// Numbers that must not be zero (`> 0` in a specification table): the
/// `nonzero` marker of a table row.
pub trait NonZero {
    /// Whether the value is present and zero.
    fn is_zero(&self) -> bool;
}

impl<const N: usize> NonZero for Num<N> {
    fn is_zero(&self) -> bool {
        self.get() == 0
    }
}

impl<T: NonZero> NonZero for Option<T> {
    fn is_zero(&self) -> bool {
        self.as_ref().is_some_and(NonZero::is_zero)
    }
}

/// Texts that a table row with the `truncate` marker cuts to their maximum
/// length after reading (Formals E.3: an IBAN of 35 characters in HIUPD).
pub trait Truncate {
    /// The value cut to its maximum length.
    fn truncate(self) -> Self;
}

impl<const N: usize> Truncate for An<N> {
    fn truncate(self) -> Self {
        self.truncated()
    }
}

impl<T: Truncate> Truncate for Option<T> {
    fn truncate(self) -> Self {
        self.map(Truncate::truncate)
    }
}

/// Numbers with bounds of their own (the `range(low..=high)` marker of a
/// table row).
pub trait InRange {
    /// Whether the value is absent or within `low..=high`.
    fn in_range(&self, low: u64, high: u64) -> bool;
}

impl<const N: usize> InRange for Num<N> {
    fn in_range(&self, low: u64, high: u64) -> bool {
        (low..=high).contains(&self.get())
    }
}

impl<T: InRange> InRange for Option<T> {
    fn in_range(&self, low: u64, high: u64) -> bool {
        self.as_ref().is_none_or(|value| value.in_range(low, high))
    }
}

/// The `tolerated` marker: an absent value of a row that the table makes
/// mandatory but the specification's own rules call optional. Missing in
/// `Strict` mode, a [`DeviationKind::MissingMandatory`] otherwise.
pub fn tolerate_missing(reader: &mut Reader<'_, '_>) -> Result<(), SegmentError> {
    if !reader.is_tolerant() {
        return Err(reader.missing());
    }
    let position = reader.position();
    reader.deviation(DeviationKind::MissingMandatory, position)
}
