//! The field walk: one description of a segment's fields drives reading and
//! writing, so the two directions cannot drift apart (docs/ARCHITECTURE.md
//! §5.2).
//!
//! A segment is a sequence of *positions* (Formals H.1.2): its data
//! elements, and inside a data element group its group elements. A field
//! occupies positions:
//!
//! - an [`Element`](super::element::Element) occupies one;
//! - a group ([`segment::group!`](crate::group)) occupies one data element
//!   when it is a field of the segment, and its own fields' positions, one
//!   after the other, when it is nested in another group (Formals H.1.2,
//!   "Sonderfall": a nested group is written without shortening, so that
//!   the positions after it stay unambiguous);
//! - a repeated field (`Vec`) occupies its maximum number of repetitions,
//!   empty ones included (Formals H.1.2, "DE1+DE1++++DE2").
//!
//! [`Reader`] and [`SegmentWriter`] move through the positions; the
//! [`Field`] and [`Slot`] traits say how a type occupies them. The
//! [`segment!`](crate::segment) and [`group!`](crate::group) macros generate
//! the walk from a table; a hand-written segment uses the same pieces.

mod markers;
mod reader;
mod slot;
mod writer;

use std::fmt;

use super::element::{An, Txt};
use super::{EncodeError, SegmentError};

pub use self::markers::{InRange, NonZero, Truncate, tolerate_missing};
pub use self::reader::Reader;
pub use self::slot::{Field, Slot};
pub use self::writer::SegmentWriter;

/// A repetition count without a maximum: the field is the last one at its
/// level and reads everything that follows.
pub const UNBOUNDED: u16 = u16::MAX;

/// The tolerances of one table row when a bank's data is read
/// (`compressible`, `skippable` markers of [`segment!`](crate::segment)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    compressible: bool,
    skippable: bool,
}

impl Row {
    /// No tolerance.
    pub const PLAIN: Self = Self { compressible: false, skippable: false };

    /// A bounded repetition that banks send with fewer positions than its
    /// maximum ([`DeviationKind::CompressedRepetition`](crate::compat::DeviationKind::CompressedRepetition)).
    #[must_use]
    pub const fn compressible(self) -> Self {
        Self { compressible: true, ..self }
    }

    /// A repetition of entries of which one unreadable one is left out
    /// ([`DeviationKind::UnreadableEntry`](crate::compat::DeviationKind::UnreadableEntry)).
    #[must_use]
    pub const fn skippable(self) -> Self {
        Self { skippable: true, ..self }
    }

    pub(crate) fn is_compressible(self) -> bool {
        self.compressible
    }

    pub(crate) fn is_skippable(self) -> bool {
        self.skippable
    }
}

/// How a field type occupies its row, for the checks of a table at compile
/// time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `T`: always present.
    Required,
    /// `Option<T>`.
    Optional,
    /// `Vec<T>`.
    Repeated,
}

/// Checks the rows of a table at compile time: each status agrees with
/// its type (`T` is `M`; `Option<T>` is `C` or `O`, or `M tolerated`),
/// and a repetition without maximum is the last row of its level. A
/// contradiction stops the build; the compiler names the table. Each row
/// is (shape, mandatory, tolerated, maximum repetitions).
pub const fn check_rows(rows: &[(Shape, bool, bool, u16)]) {
    let mut rest = rows;
    while let [(shape, mandatory, tolerated, repeat), tail @ ..] = rest {
        let consistent = match shape {
            Shape::Required => *mandatory,
            Shape::Optional => !*mandatory || *tolerated,
            Shape::Repeated => true,
        };
        assert!(consistent, "a row's status contradicts its type (T is M; Option<T> is C or O, or M tolerated)");
        let unbounded = matches!(shape, Shape::Repeated) && *repeat == UNBOUNDED;
        assert!(!unbounded || tail.is_empty(), "a repetition without maximum must be the last row");
        rest = tail;
    }
}

/// Free text a table row marked `public` shows in clear in the redacting
/// `Debug` (return texts, names of TAN methods, the bank's name).
pub trait Disclose {
    /// Writes the value in clear.
    fn disclose(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result;
}

impl<const N: usize> Disclose for An<N> {
    fn disclose(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<const N: usize> Disclose for Txt<N> {
    fn disclose(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl<T: Disclose> Disclose for Option<T> {
    fn disclose(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Some(value) => value.disclose(f),
            None => f.write_str("None"),
        }
    }
}

impl<T: Disclose> Disclose for Vec<T> {
    fn disclose(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter().map(Disclosed)).finish()
    }
}

/// A value of a `public` row, shown in clear by `Debug`.
pub struct Disclosed<'a, T: Disclose>(pub &'a T);

impl<T: Disclose> fmt::Debug for Disclosed<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.disclose(f)
    }
}

/// Which way a value travels, for the conditional rules of a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Received data: a violated rule is [`SegmentError::Malformed`] (or
    /// [`SegmentError::Missing`]) for a request and for a
    /// [`Violation::unusable`] rule, a deviation otherwise
    /// ([`Reader::rules`]).
    Decode,
    /// Data about to be sent: a violated rule is an [`EncodeError`].
    Encode,
}

/// The kind of a broken conditional rule (Formals B.3.1, status `C`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rule {
    /// The field must be set under the given conditions.
    Missing,
    /// The field must be empty under the given conditions (status `N`).
    NotAllowed,
    /// The value is outside what the field allows here.
    Invalid,
}

/// A broken conditional rule of a segment or group: the field and the rule.
///
/// A group's rule is reported under the name of the segment field that
/// holds the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Violation {
    field: &'static str,
    rule: Rule,
    unusable: bool,
}

impl Violation {
    /// `field` must be set.
    pub fn missing(field: &'static str) -> Self {
        Self { field, rule: Rule::Missing, unusable: false }
    }

    /// `field` must be empty.
    pub fn not_allowed(field: &'static str) -> Self {
        Self { field, rule: Rule::NotAllowed, unusable: false }
    }

    /// `field` has a value it may not have here.
    pub fn invalid(field: &'static str) -> Self {
        Self { field, rule: Rule::Invalid, unusable: false }
    }

    /// The same rule, whose violation makes received data unusable: an
    /// error also when a bank's data is read tolerantly.
    #[must_use]
    pub fn unusable(self) -> Self {
        Self { unusable: true, ..self }
    }

    /// Whether the violation makes received data unusable.
    pub fn is_unusable(&self) -> bool {
        self.unusable
    }

    /// The same rule, reported under another field name.
    #[must_use]
    pub fn renamed(self, field: &'static str) -> Self {
        Self { field, ..self }
    }

    /// The error when writing.
    pub fn to_encode_error(self) -> EncodeError {
        match self.rule {
            Rule::Missing => EncodeError::Missing { field: self.field },
            Rule::NotAllowed => EncodeError::NotAllowed { field: self.field },
            Rule::Invalid => EncodeError::Invalid { field: self.field },
        }
    }

    /// The error when reading.
    pub fn to_segment_error(self) -> SegmentError {
        match self.rule {
            Rule::Missing => SegmentError::missing(self.field),
            Rule::NotAllowed | Rule::Invalid => SegmentError::malformed(self.field),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_whose_status_agrees_with_their_type_pass() {
        check_rows(&[
            (Shape::Required, true, false, 1),
            (Shape::Optional, false, false, 1),
            (Shape::Optional, true, true, 1),
            (Shape::Repeated, false, false, 9),
            (Shape::Repeated, true, false, UNBOUNDED),
        ]);
    }

    #[test]
    #[should_panic(expected = "contradicts its type")]
    fn an_optional_type_with_status_m_is_refused() {
        check_rows(&[(Shape::Optional, true, false, 1)]);
    }

    #[test]
    #[should_panic(expected = "contradicts its type")]
    fn a_required_type_with_status_o_is_refused() {
        check_rows(&[(Shape::Required, false, false, 1)]);
    }

    #[test]
    #[should_panic(expected = "must be the last row")]
    fn an_unbounded_repetition_before_another_row_is_refused() {
        check_rows(&[(Shape::Repeated, false, false, UNBOUNDED), (Shape::Required, true, false, 1)]);
    }
}
