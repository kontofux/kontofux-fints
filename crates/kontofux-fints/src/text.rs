//! Conversion between Rust strings and the protocol's character set.
//!
//! **Unstable:** not covered by semver (docs/API.md §2); feature `unstable-protocol`.
//!
//! FinTS text is ISO 8859 with the code set and language subset a bank
//! announces in its parameter data; in practice ISO 8859-1 (Formals B.1).
//! Decoding is infallible, encoding is not: a character the bank cannot
//! represent is an error, never a silent replacement: replacing a character
//! (for example `€` by `EUR`) is a decision of the application.

use std::fmt;

/// A character that has no representation in ISO 8859-1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unrepresentable {
    character: char,
    position: usize,
}

impl Unrepresentable {
    /// The offending character.
    pub fn character(&self) -> char {
        self.character
    }

    /// Its position in the input, counted in characters from zero.
    pub fn position(&self) -> usize {
        self.position
    }
}

impl fmt::Display for Unrepresentable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "character {:?} at position {} is not in ISO 8859-1", self.character, self.position)
    }
}

impl std::error::Error for Unrepresentable {}

/// Decodes ISO 8859-1 bytes. Every byte is a character, so this cannot fail.
pub fn from_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Encodes text as ISO 8859-1, refusing the first character above U+00FF.
pub fn to_latin1(text: &str) -> Result<Vec<u8>, Unrepresentable> {
    text.chars()
        .enumerate()
        .map(|(position, character)| u8::try_from(character).map_err(|_| Unrepresentable { character, position }))
        .collect()
}

/// The length byte that [`push_prefixed`] writes for a text too long for
/// one byte: never the length of a text, refused by [`take_prefixed`].
const UNREPRESENTABLE_LEN: u8 = u8::MAX;

/// Appends `bytes` with a one-byte length in front: the persisted form of
/// the short validated texts (ids, references; at most 64 bytes by their
/// types). A text that breaks that bound is written as the
/// length 255 alone, which [`take_prefixed`] refuses: the stored value fails
/// to load instead of being cut to a different, plausible one.
pub(crate) fn push_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    match u8::try_from(bytes.len()) {
        Ok(len) if len != UNREPRESENTABLE_LEN => {
            out.push(len);
            out.extend_from_slice(bytes);
        }
        _ => out.push(UNREPRESENTABLE_LEN),
    }
}

/// Takes a text written by [`push_prefixed`] from the front of `input`;
/// `None` if the input ends early or holds the length 255.
pub(crate) fn take_prefixed<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (&len, rest) = input.split_first()?;
    if len == UNREPRESENTABLE_LEN {
        return None;
    }
    let (text, rest) = rest.split_at_checked(usize::from(len))?;
    *input = rest;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin1_round_trips_every_byte() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(to_latin1(&from_latin1(&all)).unwrap(), all);
        assert_eq!(from_latin1(b"Gr\xFC\xDFe"), "Grüße");
    }

    #[test]
    fn characters_outside_latin1_are_refused_with_their_position() {
        let error = to_latin1("10 €").unwrap_err();
        assert_eq!((error.character(), error.position()), ('€', 3));
    }

    #[test]
    fn a_prefixed_text_reads_back_as_written() {
        let mut out = Vec::new();
        push_prefixed(&mut out, b"DIALOG-1");
        push_prefixed(&mut out, b"");
        let mut input = out.as_slice();
        assert_eq!(take_prefixed(&mut input), Some(&b"DIALOG-1"[..]));
        assert_eq!(take_prefixed(&mut input), Some(&b""[..]));
        assert!(input.is_empty());
    }

    #[test]
    fn a_text_too_long_for_its_length_byte_fails_to_load_instead_of_being_cut() {
        // No plausible wrong value from a broken invariant.
        let mut out = Vec::new();
        push_prefixed(&mut out, &[b'x'; 255]);
        assert_eq!(out, [255]);
        assert_eq!(take_prefixed(&mut out.as_slice()), None);
    }

    #[test]
    fn a_prefixed_text_beyond_the_input_is_refused() {
        assert_eq!(take_prefixed(&mut &[3, b'a'][..]), None);
        assert_eq!(take_prefixed(&mut &[][..]), None);
    }
}
