//! Writing the fields of a segment, position by position.

use super::super::EncodeError;
use super::super::element::{Element, ElementError};
use crate::v3::wire::{RawValue, Writer};

/// Writes the typed fields of one segment through the strict wire writer,
/// position by position.
#[derive(Debug)]
pub struct SegmentWriter<'a> {
    writer: &'a mut Writer,
    in_group: bool,
    first_in_group: bool,
    field: &'static str,
}

impl<'a> SegmentWriter<'a> {
    /// Wraps a wire writer that is positioned after a segment head.
    pub fn new(writer: &'a mut Writer) -> Self {
        Self { writer, in_group: false, first_in_group: false, field: "" }
    }

    /// The wire writer, for hand-written segment codecs.
    pub fn wire(&mut self) -> &mut Writer {
        self.writer
    }

    /// Names the segment field written next; errors inside it carry the
    /// name.
    pub fn field(&mut self, name: &'static str) {
        self.field = name;
    }

    /// The name of the segment field being written.
    pub fn field_name(&self) -> &'static str {
        self.field
    }

    /// Moves to the next position.
    fn next_position(&mut self) -> Result<(), EncodeError> {
        if !self.in_group {
            self.writer.next_element()?;
        } else if self.first_in_group {
            self.first_in_group = false;
        } else {
            self.writer.next_group_element()?;
        }
        Ok(())
    }

    /// Moves past one position without writing: an absent element.
    pub fn skip(&mut self) -> Result<(), EncodeError> {
        self.next_position()
    }

    /// Writes one element at the next position.
    pub fn element<E: Element>(&mut self, value: &E) -> Result<(), EncodeError> {
        self.next_position()?;
        let field = self.field;
        let raw = value.encode().map_err(|error| element_error(field, error))?;
        match raw {
            RawValue::Text(bytes) => self.writer.text(&bytes)?,
            RawValue::Binary(bytes) => self.writer.binary(bytes)?,
        }
        Ok(())
    }

    /// Writes a secret (PIN, TAN: `an ..max`) at the next position. Its
    /// ISO 8859-1 copy is erased before this returns; the finished message
    /// is erased by its owner.
    pub fn secret_text(&mut self, secret: &str, max: usize) -> Result<(), EncodeError> {
        let field = self.field;
        if secret.chars().count() > max {
            return Err(EncodeError::TooLong { field, max });
        }
        self.next_position()?;
        let bytes = secret_latin1(secret).ok_or(EncodeError::UnrepresentableSecret { field })?;
        self.writer.text(&bytes)?;
        Ok(())
    }

    /// Writes a group: at the segment level into one data element, nested
    /// in a group into the following group elements.
    pub fn group(&mut self, write: impl FnOnce(&mut Self) -> Result<(), EncodeError>) -> Result<(), EncodeError> {
        if self.in_group {
            return write(self);
        }
        self.writer.next_element()?;
        self.in_group = true;
        self.first_in_group = true;
        let result = write(self);
        self.in_group = false;
        result
    }
}

/// A secret as ISO 8859-1, in a buffer that is erased when dropped and is
/// never reallocated (a character takes at least one byte of `secret`);
/// `None` if a character has no representation. The error names no
/// character: it would be part of the secret.
fn secret_latin1(secret: &str) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let mut bytes = zeroize::Zeroizing::new(Vec::with_capacity(secret.len()));
    for character in secret.chars() {
        bytes.push(u8::try_from(character).ok()?);
    }
    Some(bytes)
}

/// An element that cannot be written, as the error of its field.
fn element_error(field: &'static str, error: ElementError) -> EncodeError {
    match error {
        ElementError::TooLong { max } => EncodeError::TooLong { field, max },
        ElementError::Unrepresentable { character } => EncodeError::Unrepresentable { field, character },
        _ => EncodeError::Invalid { field },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_with_a_character_outside_the_character_set_is_refused_without_naming_it() {
        // PIN and TAN are `an` in ISO 8859-1 [PINTAN D "Benutzerdefinierte
        // Signatur", Formals B.1]; the error must not carry the secret.
        for secret in ["\u{20ac}", "12\u{20ac}45", "ab\u{1f600}"] {
            let mut wire = Writer::new();
            let head = crate::v3::wire::SegmentHead {
                id: crate::types::SegmentId::from_static("HNSHA"),
                number: 5,
                version: 2,
                reference: None,
            };
            wire.begin_segment(&head).unwrap();
            let mut writer = SegmentWriter::new(&mut wire);
            writer.field("pin");

            let error = writer.secret_text(secret, 99).unwrap_err();

            assert_eq!(error, EncodeError::UnrepresentableSecret { field: "pin" });
            for text in [error.to_string(), format!("{error:?}")] {
                let revealed = secret.chars().filter(|c| !c.is_ascii()).any(|c| text.contains(c));
                assert!(!text.contains(secret) && !revealed, "{text}");
            }
        }
    }
}
