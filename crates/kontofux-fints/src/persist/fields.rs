//! Values nested in a section: a list of tagged fields in the section
//! format of the envelope (`{ tag: u16  length: u32  bytes }*`), with typed
//! accessors for the few kinds of value the persisted formats need.
//!
//! Reading is strict: a known tag that appears twice, or a value of the
//! wrong size, is [`StateError::Corrupt`]. Unknown tags are left alone, so
//! that a newer release can add fields.

use super::{Section, read_sections, write_sections};
use crate::state::StateError;

/// Collects the fields of one nested value.
#[derive(Debug, Default)]
pub(crate) struct Fields {
    sections: Vec<Section>,
}

impl Fields {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A field with arbitrary bytes.
    pub(crate) fn bytes(&mut self, tag: u16, bytes: Vec<u8>) -> &mut Self {
        self.sections.push(Section { tag, bytes });
        self
    }

    /// A text field, as UTF-8.
    pub(crate) fn text(&mut self, tag: u16, text: &str) -> &mut Self {
        self.bytes(tag, text.as_bytes().to_vec())
    }

    /// A number, big-endian.
    pub(crate) fn number(&mut self, tag: u16, value: u64) -> &mut Self {
        self.bytes(tag, value.to_be_bytes().to_vec())
    }

    /// A field whose presence is the value.
    pub(crate) fn flag(&mut self, tag: u16, set: bool) -> &mut Self {
        if set {
            self.bytes(tag, Vec::new());
        }
        self
    }

    /// The fields in their persisted form.
    pub(crate) fn finish(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_sections(&mut out, &self.sections);
        out
    }
}

/// The fields of a nested value that was read back.
#[derive(Debug)]
pub(crate) struct Found {
    sections: Vec<Section>,
}

impl Found {
    /// Reads the fields of a nested value. `input` is untrusted.
    pub(crate) fn read(input: &[u8]) -> Result<Self, StateError> {
        Ok(Self { sections: read_sections(input)? })
    }

    /// The bytes of the field `tag`, if present; a repeated field is corrupt.
    pub(crate) fn bytes(&self, tag: u16) -> Result<Option<&[u8]>, StateError> {
        let mut matching = self.sections.iter().filter(|section| section.tag == tag);
        let first = matching.next();
        if matching.next().is_some() {
            return Err(StateError::Corrupt);
        }
        Ok(first.map(|section| section.bytes.as_slice()))
    }

    /// A text field.
    pub(crate) fn text(&self, tag: u16) -> Result<Option<String>, StateError> {
        self.bytes(tag)?
            .map(|bytes| std::str::from_utf8(bytes).map(str::to_owned).map_err(|_| StateError::Corrupt))
            .transpose()
    }

    /// A mandatory text field.
    pub(crate) fn required_text(&self, tag: u16) -> Result<String, StateError> {
        self.text(tag)?.ok_or(StateError::Corrupt)
    }

    /// A number field.
    pub(crate) fn number(&self, tag: u16) -> Result<Option<u64>, StateError> {
        self.bytes(tag)?
            .map(|bytes| <[u8; 8]>::try_from(bytes).map(u64::from_be_bytes).map_err(|_| StateError::Corrupt))
            .transpose()
    }

    /// A mandatory number field that must fit `T`.
    pub(crate) fn required_number<T: TryFrom<u64>>(&self, tag: u16) -> Result<T, StateError> {
        let value = self.number(tag)?.ok_or(StateError::Corrupt)?;
        T::try_from(value).map_err(|_| StateError::Corrupt)
    }

    /// A flag field.
    pub(crate) fn flag(&self, tag: u16) -> Result<bool, StateError> {
        Ok(self.bytes(tag)?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_round_trip_with_their_types() {
        let bytes = Fields::new().text(1, "Bitte TAN").number(2, 300).flag(3, true).flag(4, false).finish();
        let found = Found::read(&bytes).unwrap();
        assert_eq!(found.text(1).unwrap().as_deref(), Some("Bitte TAN"));
        assert_eq!(found.required_number::<u16>(2).unwrap(), 300);
        assert!(found.flag(3).unwrap() && !found.flag(4).unwrap());
        assert_eq!(found.text(9).unwrap(), None);
    }

    #[test]
    fn repeated_or_misshapen_fields_are_corrupt() {
        let twice = Fields::new().text(1, "a").text(1, "b").finish();
        assert_eq!(Found::read(&twice).unwrap().text(1), Err(StateError::Corrupt));
        let short = Fields::new().bytes(2, vec![1, 2]).finish();
        assert_eq!(Found::read(&short).unwrap().number(2), Err(StateError::Corrupt));
        let large = Fields::new().number(2, 70_000).finish();
        assert_eq!(Found::read(&large).unwrap().required_number::<u16>(2), Err(StateError::Corrupt));
        let not_utf8 = Fields::new().bytes(1, vec![0xFF]).finish();
        assert_eq!(Found::read(&not_utf8).unwrap().text(1), Err(StateError::Corrupt));
        assert_eq!(Found::read(&[0, 1, 0]).err(), Some(StateError::Truncated));
    }
}
