//! Reading the fields of a segment, position by position.

use super::super::element::Element;
use super::super::{DecodeCx, Role, SegmentError};
use super::{Direction, Row, Violation};
use crate::compat::{Conformance, Deviation, DeviationKind, Location};
use crate::types::ElementRef;
use crate::v3::wire::{RawSegment, RawValue};

/// A position of a [`Reader`] to go back to, with the deviations recorded
/// up to it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    element: u16,
    group_element: Option<u16>,
    deviations: usize,
}

/// Moves through the positions of a raw segment while its fields are read.
#[derive(Debug)]
pub struct Reader<'r, 'c> {
    raw: RawSegment<'r, 'r>,
    cx: &'r mut DecodeCx<'c>,
    role: Role,
    element: u16,
    group_element: Option<u16>,
    field: &'static str,
    /// Where the current field starts.
    start: ElementRef,
    /// The tolerances of the current table row.
    row: Row,
    /// The deviations recorded before this segment, to go back to if it
    /// fails.
    before: usize,
    /// The error of an item that a compressed repetition took for the end
    /// of its repetitions: the error to report if the rest of the segment
    /// does not read either.
    masked: Option<SegmentError>,
}

impl<'r, 'c> Reader<'r, 'c> {
    /// A reader for a segment of `role`, positioned at data element 2, the
    /// first after the head.
    pub fn new(raw: RawSegment<'r, 'r>, cx: &'r mut DecodeCx<'c>, role: Role) -> Self {
        let before = cx.mark();
        let start = ElementRef { element: 2, group_element: None };
        Self { raw, cx, role, element: 2, group_element: None, field: "", start, row: Row::PLAIN, before, masked: None }
    }

    /// Names the segment field read next; errors inside it carry the name.
    pub fn field(&mut self, name: &'static str) {
        self.field = name;
        self.start = self.position();
    }

    /// Sets the tolerances of the table row read next.
    pub fn row(&mut self, row: Row) {
        self.row = row;
    }

    /// The tolerances of the table row being read.
    pub(crate) fn current_row(&self) -> Row {
        self.row
    }

    /// The name of the segment field being read.
    pub fn field_name(&self) -> &'static str {
        self.field
    }

    /// The current field is missing.
    pub fn missing(&self) -> SegmentError {
        SegmentError::Missing { field: self.field, at: Some(self.start) }
    }

    /// The current field is malformed.
    pub fn malformed(&self) -> SegmentError {
        SegmentError::Malformed { field: self.field, at: Some(self.start), cause: None }
    }

    /// Whether a value follows at the current level: in the rest of the
    /// segment, or in the rest of the current group.
    pub fn has_more(&self) -> bool {
        match self.group_element {
            None => self.element <= self.raw.element_count(),
            Some(group_element) => group_element <= self.raw.group_count(self.element),
        }
    }

    /// The raw value at the current position, moving past it.
    pub fn next_value(&mut self) -> Result<Option<&'r RawValue<'r>>, SegmentError> {
        let value = match self.group_element {
            None => {
                if self.raw.group_count(self.element) > 1 {
                    return Err(self.malformed());
                }
                self.raw.de(self.element)
            }
            Some(group_element) => self.raw.ge(self.element, group_element),
        };
        self.advance()?;
        Ok(value)
    }

    fn advance(&mut self) -> Result<(), SegmentError> {
        let overflow = || SegmentError::malformed(self.field);
        match &mut self.group_element {
            None => self.element = self.element.checked_add(1).ok_or_else(overflow)?,
            Some(group_element) => *group_element = group_element.checked_add(1).ok_or_else(overflow)?,
        }
        Ok(())
    }

    /// Reads one element at the current position. Tolerated deviations of
    /// its format are reported through the decode context.
    pub fn element<E: Element>(&mut self) -> Result<Option<E>, SegmentError> {
        let position = self.position();
        let Some(value) = self.next_value()? else {
            return Ok(None);
        };
        let field = self.field;
        let tolerated = E::decode_tolerant(value).map_err(|cause| SegmentError::Malformed {
            field,
            at: Some(position),
            cause: Some(cause),
        })?;
        for kind in tolerated.deviations() {
            // For the strict reading a code list is the format: a value
            // outside it is malformed, not a deviation.
            if kind == DeviationKind::UnknownCodeValue && !self.is_tolerant() {
                let cause = Some(super::super::element::ElementError::UnknownCode);
                return Err(SegmentError::Malformed { field, at: Some(position), cause });
            }
            self.deviation(kind, position)?;
        }
        Ok(Some(tolerated.into_value()))
    }

    /// Reads a secret (PIN, TAN: `an ..max`) at the current position as
    /// ISO 8859-1. The caller wraps it at once in the type that erases it.
    pub fn secret_text(&mut self, max: usize) -> Result<Option<String>, SegmentError> {
        let Some(value) = self.next_value()? else {
            return Ok(None);
        };
        let RawValue::Text(bytes) = value else {
            return Err(self.malformed());
        };
        if bytes.len() > max {
            return Err(self.malformed());
        }
        // Sized for the longest encoding up front (a byte becomes at most two
        // in UTF-8), so that no reallocation leaves a copy behind.
        let mut secret = String::with_capacity(bytes.len().saturating_mul(2));
        secret.extend(bytes.iter().map(|&byte| char::from(byte)));
        Ok(Some(secret))
    }

    /// Reports a deviation at `position` of this segment.
    pub fn deviation(&mut self, kind: DeviationKind, position: ElementRef) -> Result<(), SegmentError> {
        let head = self.raw.head();
        let location = Location { segment: Some(head.id), number: Some(head.number), element: Some(position) };
        self.cx.deviation(Deviation::new(kind, location))
    }

    /// The current position, to come back to with [`Reader::reset`].
    pub(crate) fn mark(&self) -> Mark {
        Mark { element: self.element, group_element: self.group_element, deviations: self.cx.mark() }
    }

    /// Goes back to `mark`, forgetting the deviations recorded since.
    pub(crate) fn reset(&mut self, mark: Mark) {
        self.element = mark.element;
        self.group_element = mark.group_element;
        self.cx.forget_since(mark.deviations);
    }

    /// Whether deviations are accepted.
    pub(crate) fn is_tolerant(&self) -> bool {
        self.cx.conformance() == Conformance::Tolerant
    }

    /// Applies the outcome of the table's rules to received data. Rules
    /// hold for a request the bank reads (the mock bank) and for a
    /// [`Violation::unusable`] one. A bank's data that breaks any other
    /// rule is still usable: read with [`DeviationKind::RuleViolated`] in
    /// `Tolerant` mode, refused with the rule's error in `Strict` mode.
    ///
    /// `rules` gives the outcome for a direction. The rules of writing are
    /// applied only where the data must be writable again (the round trip
    /// of the registry): a table may enforce a rule when writing and read a
    /// bank's data as it comes.
    pub fn rules(&mut self, rules: impl Fn(Direction) -> Result<(), Violation>) -> Result<(), SegmentError> {
        if let Err(violation) = rules(Direction::Decode) {
            if self.role == Role::Request || violation.is_unusable() || !self.is_tolerant() {
                return Err(violation.to_segment_error());
            }
            let head = self.raw.head();
            self.cx.deviation(Deviation::new(DeviationKind::RuleViolated, Location::segment(head.id, head.number)))?;
        }
        if self.cx.is_writable() {
            rules(Direction::Encode).map_err(Violation::to_segment_error)?;
        }
        Ok(())
    }

    /// Leaves out the unreadable entry of a repeated field that starts at
    /// the current position and occupies `width` positions when nested in
    /// a group (one data element at the segment level), with
    /// [`DeviationKind::UnreadableEntry`]. `false` if its width is unknown.
    pub(crate) fn skip_entry(&mut self, width: Option<u16>) -> Result<bool, SegmentError> {
        let position = self.position();
        let advanced = match &mut self.group_element {
            None => self.element.checked_add(1).map(|next| self.element = next),
            Some(group_element) => {
                width.and_then(|width| group_element.checked_add(width)).map(|next| *group_element = next)
            }
        };
        if advanced.is_none() {
            return Ok(false);
        }
        self.deviation(DeviationKind::UnreadableEntry, position)?;
        Ok(true)
    }

    /// Ends a compressed repetition at the current position, keeping
    /// `error`, the reason its item did not read, for [`Reader::outcome`].
    pub(crate) fn compress(&mut self, error: SegmentError) -> Result<(), SegmentError> {
        let position = self.position();
        self.masked.get_or_insert(error);
        self.deviation(DeviationKind::CompressedRepetition, position)
    }

    /// The result of the segment: on failure, the error a compressed
    /// repetition masked if there is one, and none of the deviations
    /// recorded while reading it.
    pub fn outcome<T>(&mut self, result: Result<T, SegmentError>) -> Result<T, SegmentError> {
        result.map_err(|error| {
            self.cx.forget_since(self.before);
            match error {
                SegmentError::Wire(_) => error,
                error => self.masked.take().unwrap_or(error),
            }
        })
    }

    /// The position of the next value.
    pub fn position(&self) -> ElementRef {
        ElementRef { element: self.element, group_element: self.group_element }
    }

    /// Reads a group: at the segment level it occupies one data element,
    /// whose group elements `read` walks; nested in a group it continues
    /// with the following group elements. Group elements beyond the ones
    /// `read` consumed make the field malformed.
    pub fn group<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, SegmentError>) -> Result<T, SegmentError> {
        if self.group_element.is_some() {
            return read(self);
        }
        self.group_element = Some(1);
        let result = read(self);
        let excess = self.has_more();
        self.group_element = None;
        let value = result?;
        if excess {
            let at = Some(ElementRef { element: self.element, group_element: None });
            return Err(SegmentError::Malformed { field: self.field, at, cause: None });
        }
        self.advance()?;
        Ok(value)
    }

    /// Ends the segment: data elements beyond the last field are refused.
    pub fn finish(&self) -> Result<(), SegmentError> {
        if self.has_more() {
            return Err(SegmentError::Excess { element: self.element });
        }
        Ok(())
    }
}
