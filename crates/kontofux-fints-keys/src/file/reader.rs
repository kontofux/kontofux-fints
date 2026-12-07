//! Reading a key file front to back: its header ([`super::envelope`]) and
//! its plaintext ([`super::content`]). Running out is the reader's
//! `exhausted` error: "not a key file" for the header, "corrupt" for the
//! authenticated plaintext.

use super::params::KeyFileError;

/// The bytes not read yet, and the error of running out of them.
pub(super) struct Reader<'a> {
    rest: &'a [u8],
    exhausted: KeyFileError,
}

impl<'a> Reader<'a> {
    /// Reads `bytes`; running out, or an invalid text, is `exhausted`.
    pub(super) fn new(bytes: &'a [u8], exhausted: KeyFileError) -> Self {
        Self { rest: bytes, exhausted }
    }

    /// The bytes not read yet.
    pub(super) fn rest(&self) -> &'a [u8] {
        self.rest
    }

    /// Whether everything was read.
    pub(super) fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// The next `length` bytes.
    pub(super) fn take(&mut self, length: usize) -> Result<&'a [u8], KeyFileError> {
        let (taken, rest) = self.rest.split_at_checked(length).ok_or_else(|| self.exhausted.clone())?;
        self.rest = rest;
        Ok(taken)
    }

    /// Everything not read yet.
    pub(super) fn take_rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.rest)
    }

    /// A reader of the next `length` bytes, with the same error.
    pub(super) fn sub(&mut self, length: usize) -> Result<Self, KeyFileError> {
        Ok(Self::new(self.take(length)?, self.exhausted.clone()))
    }

    pub(super) fn array<const N: usize>(&mut self) -> Result<[u8; N], KeyFileError> {
        self.take(N)?.try_into().map_err(|_| self.exhausted.clone())
    }

    pub(super) fn byte(&mut self) -> Result<u8, KeyFileError> {
        Ok(u8::from_be_bytes(self.array()?))
    }

    pub(super) fn u16(&mut self) -> Result<u16, KeyFileError> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub(super) fn u32(&mut self) -> Result<u32, KeyFileError> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    pub(super) fn u64(&mut self) -> Result<u64, KeyFileError> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    /// A text of at most 255 bytes, its length first.
    pub(super) fn short_text(&mut self) -> Result<&'a str, KeyFileError> {
        let length = usize::from(self.byte()?);
        std::str::from_utf8(self.take(length)?).map_err(|_| self.exhausted.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_out_is_the_readers_error() {
        let mut header = Reader::new(&[1, 2, 3], KeyFileError::NotAKeyFile);
        assert_eq!(header.u16(), Ok(0x0102));
        assert_eq!(header.u16(), Err(KeyFileError::NotAKeyFile));
        assert_eq!(header.rest(), [3], "a failed read consumes nothing");
        let mut plaintext = Reader::new(&[2, 0xFF, 0xFE], KeyFileError::Corrupt);
        assert_eq!(plaintext.short_text(), Err(KeyFileError::Corrupt));
    }
}
