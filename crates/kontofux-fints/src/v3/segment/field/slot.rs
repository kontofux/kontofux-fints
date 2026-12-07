//! How field types occupy positions: [`Field`] for elements and groups,
//! [`Slot`] for mandatory, optional and repeated table rows.

use super::super::element::Element;
use super::super::{EncodeError, SegmentError};
use super::{Reader, SegmentWriter, Shape, UNBOUNDED};
use crate::v3::wire::WireError;

/// A type that occupies positions of a segment: an [`Element`] or a group.
pub trait Field: Sized {
    /// Reads the field at the reader's position and moves past it.
    /// `Ok(None)` if all of its positions are empty.
    fn read(reader: &mut Reader<'_, '_>) -> Result<Option<Self>, SegmentError>;

    /// Writes the field at the writer's position and moves past it.
    fn write(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError>;

    /// Moves past the field's positions without writing: an absent value.
    fn skip(writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError>;

    /// The value that all-empty positions stand for, if any: a group whose
    /// elements are all optional is present with nothing in it, so a
    /// mandatory group of that kind is never missing. `None` for elements.
    fn absent() -> Option<Self> {
        None
    }

    /// How many positions the field occupies when nested in a group: one
    /// for an element, the sum of its rows for a group; `None` if it ends
    /// with a repetition without maximum.
    fn width() -> Option<u16> {
        Some(1)
    }
}

impl<E: Element> Field for E {
    fn read(reader: &mut Reader<'_, '_>) -> Result<Option<Self>, SegmentError> {
        reader.element()
    }

    fn write(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.element(self)
    }

    fn skip(writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.skip()
    }
}

/// How a field type of a table row is read and written: as a mandatory
/// value (`T`), an optional one (`Option<T>`) or a repeated one (`Vec<T>`,
/// up to `repeat` times).
pub trait Slot: Sized {
    /// What was read before the mandatory check.
    type Partial;

    /// How the type occupies its row.
    const SHAPE: Shape;

    /// How many positions the slot occupies when nested in a group, with
    /// `repeat` repetitions at most.
    fn width(repeat: u16) -> Option<u16>;

    /// What was read from empty positions.
    fn nothing() -> Self::Partial;

    /// Reads the positions of the slot.
    fn read(reader: &mut Reader<'_, '_>, repeat: u16) -> Result<Self::Partial, SegmentError>;

    /// Whether anything was present.
    fn is_present(partial: &Self::Partial) -> bool;

    /// The value, or `None` if a mandatory one is absent. `mandatory`
    /// (status `M`) matters for a repeated slot only: a plain value is always
    /// needed, an optional one never.
    fn complete(partial: Self::Partial, mandatory: bool) -> Option<Self>;

    /// Writes the positions of the slot.
    fn write(&self, writer: &mut SegmentWriter<'_>, repeat: u16, mandatory: bool) -> Result<(), EncodeError>;

    /// Moves past the positions of the slot without writing.
    fn skip(writer: &mut SegmentWriter<'_>, repeat: u16) -> Result<(), EncodeError>;

    /// Reads and completes; an absent mandatory value is
    /// [`SegmentError::Missing`].
    fn take(reader: &mut Reader<'_, '_>, repeat: u16, mandatory: bool) -> Result<Self, SegmentError> {
        let partial = Self::read(reader, repeat)?;
        Self::complete(partial, mandatory).ok_or_else(|| reader.missing())
    }
}

impl<T: Field> Slot for T {
    type Partial = Option<T>;
    const SHAPE: Shape = Shape::Required;

    fn width(_repeat: u16) -> Option<u16> {
        T::width()
    }

    fn nothing() -> Option<T> {
        None
    }

    fn read(reader: &mut Reader<'_, '_>, _repeat: u16) -> Result<Option<T>, SegmentError> {
        T::read(reader)
    }

    fn is_present(partial: &Option<T>) -> bool {
        partial.is_some()
    }

    fn complete(partial: Option<T>, _mandatory: bool) -> Option<Self> {
        partial.or_else(T::absent)
    }

    fn write(&self, writer: &mut SegmentWriter<'_>, _repeat: u16, _mandatory: bool) -> Result<(), EncodeError> {
        Field::write(self, writer)
    }

    fn skip(writer: &mut SegmentWriter<'_>, _repeat: u16) -> Result<(), EncodeError> {
        T::skip(writer)
    }
}

impl<T: Field> Slot for Option<T> {
    type Partial = Option<T>;
    const SHAPE: Shape = Shape::Optional;

    fn width(_repeat: u16) -> Option<u16> {
        T::width()
    }

    fn nothing() -> Option<T> {
        None
    }

    fn read(reader: &mut Reader<'_, '_>, _repeat: u16) -> Result<Option<T>, SegmentError> {
        T::read(reader)
    }

    fn is_present(partial: &Option<T>) -> bool {
        partial.is_some()
    }

    fn complete(partial: Option<T>, _mandatory: bool) -> Option<Self> {
        Some(partial)
    }

    fn write(&self, writer: &mut SegmentWriter<'_>, _repeat: u16, _mandatory: bool) -> Result<(), EncodeError> {
        match self {
            Some(value) => value.write(writer),
            None => T::skip(writer),
        }
    }

    fn skip(writer: &mut SegmentWriter<'_>, _repeat: u16) -> Result<(), EncodeError> {
        T::skip(writer)
    }
}

impl<T: Field> Slot for Vec<T> {
    type Partial = Vec<T>;
    const SHAPE: Shape = Shape::Repeated;

    fn width(repeat: u16) -> Option<u16> {
        if repeat == UNBOUNDED { None } else { T::width()?.checked_mul(repeat) }
    }

    fn nothing() -> Vec<T> {
        Vec::new()
    }

    /// Reads up to `repeat` repetitions; empty ones are skipped. Reading
    /// stops early where nothing follows at this level any more.
    ///
    /// An item that does not read fails the segment, except when a bank's
    /// data is read tolerantly and the row allows it ([`super::Row`]):
    ///
    /// - `skippable`: the item is left out with
    ///   [`DeviationKind::UnreadableEntry`](crate::compat::DeviationKind::UnreadableEntry)
    ///   and the next one is read;
    /// - `compressible`: a bounded repetition keeps all its positions
    ///   (Formals H.1.2), but banks send fewer, followed directly by the next
    ///   element. The repetitions end there with
    ///   [`DeviationKind::CompressedRepetition`](crate::compat::DeviationKind::CompressedRepetition)
    ///   and the position is left to the next field; if the rest of the
    ///   segment does not read either, the item's error is reported
    ///   ([`Reader::outcome`]).
    fn read(reader: &mut Reader<'_, '_>, repeat: u16) -> Result<Vec<T>, SegmentError> {
        let row = reader.current_row();
        let mut items = Vec::new();
        for _ in 0..repeat {
            if !reader.has_more() {
                break;
            }
            let mark = reader.mark();
            match T::read(reader) {
                Ok(Some(item)) => items.push(item),
                Ok(None) => {}
                Err(error) if reader.is_tolerant() && !matches!(error, SegmentError::Wire(WireError::Limit(_))) => {
                    reader.reset(mark);
                    if row.is_skippable() && reader.skip_entry(T::width())? {
                        continue;
                    }
                    if row.is_compressible() && repeat != UNBOUNDED {
                        reader.compress(error)?;
                        break;
                    }
                    return Err(error);
                }
                Err(error) => return Err(error),
            }
        }
        Ok(items)
    }

    fn is_present(partial: &Vec<T>) -> bool {
        !partial.is_empty()
    }

    fn complete(partial: Vec<T>, mandatory: bool) -> Option<Self> {
        (!mandatory || !partial.is_empty()).then_some(partial)
    }

    /// Writes the items and, for a bounded repetition, the empty positions
    /// of the missing ones, so that a following field keeps its position.
    fn write(&self, writer: &mut SegmentWriter<'_>, repeat: u16, mandatory: bool) -> Result<(), EncodeError> {
        let field = writer.field_name();
        if mandatory && self.is_empty() {
            return Err(EncodeError::Missing { field });
        }
        if self.len() > usize::from(repeat) {
            return Err(EncodeError::Invalid { field });
        }
        for item in self {
            item.write(writer)?;
        }
        if repeat != UNBOUNDED {
            for _ in self.len()..usize::from(repeat) {
                T::skip(writer)?;
            }
        }
        Ok(())
    }

    /// Moves past every repetition of a bounded slot; an unbounded one is
    /// the last at its level and has no positions to keep.
    fn skip(writer: &mut SegmentWriter<'_>, repeat: u16) -> Result<(), EncodeError> {
        if repeat != UNBOUNDED {
            for _ in 0..repeat {
                T::skip(writer)?;
            }
        }
        Ok(())
    }
}
