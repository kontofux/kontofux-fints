//! The character encoding of the institute list.
//!
//! The list is distributed as a spreadsheet export in Windows-1252 (the
//! German umlauts as Latin-1 bytes, the en dash as `0x96`). Should a later
//! list come in UTF-8, it is recognised: a byte order mark, or bytes that
//! are valid UTF-8 as a whole. German text in Windows-1252 is practically
//! never valid UTF-8 (an umlaut byte would have to be followed by
//! continuation bytes), and text in plain ASCII reads the same either way.

use std::fmt;

/// The encoding a list was read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8, with or without a byte order mark.
    Utf8,
    /// Windows-1252 (Latin-1 with printable characters in `0x80..=0x9F`).
    Windows1252,
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Utf8 => "UTF-8",
            Self::Windows1252 => "Windows-1252",
        })
    }
}

/// Why the bytes are no text in either encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingError {
    /// The data starts with a UTF-8 byte order mark but is not UTF-8; the
    /// offset of the first invalid byte.
    InvalidUtf8(usize),
    /// A byte that Windows-1252 leaves undefined, at this offset.
    Undefined(usize),
}

/// Windows-1252 in `0x80..=0x9F`; `None` where the code page defines no
/// character (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`). Every other byte is
/// the Unicode code point of the same number, as in Latin-1.
const HIGH_CONTROL_RANGE: [Option<char>; 32] = [
    Some('\u{20AC}'),
    None,
    Some('\u{201A}'),
    Some('\u{0192}'),
    Some('\u{201E}'),
    Some('\u{2026}'),
    Some('\u{2020}'),
    Some('\u{2021}'),
    Some('\u{02C6}'),
    Some('\u{2030}'),
    Some('\u{0160}'),
    Some('\u{2039}'),
    Some('\u{0152}'),
    None,
    Some('\u{017D}'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('\u{2022}'),
    Some('\u{2013}'),
    Some('\u{2014}'),
    Some('\u{02DC}'),
    Some('\u{2122}'),
    Some('\u{0161}'),
    Some('\u{203A}'),
    Some('\u{0153}'),
    None,
    Some('\u{017E}'),
    Some('\u{0178}'),
];

/// Decodes the list to text and says which encoding it was in.
///
/// # Errors
///
/// [`EncodingError`] for data with a UTF-8 byte order mark that is not
/// UTF-8, or with a byte Windows-1252 does not define.
pub fn decode(bytes: &[u8]) -> Result<(String, Encoding), EncodingError> {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return match std::str::from_utf8(rest) {
            Ok(text) => Ok((text.to_owned(), Encoding::Utf8)),
            Err(error) => Err(EncodingError::InvalidUtf8(error.valid_up_to().saturating_add(3))),
        };
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_owned(), Encoding::Utf8));
    }
    bytes
        .iter()
        .enumerate()
        .map(|(offset, &byte)| windows_1252(byte).ok_or(EncodingError::Undefined(offset)))
        .collect::<Result<String, _>>()
        .map(|text| (text, Encoding::Windows1252))
}

fn windows_1252(byte: u8) -> Option<char> {
    match byte {
        0x80..=0x9F => HIGH_CONTROL_RANGE.get(usize::from(byte & 0x1F)).copied().flatten(),
        _ => Some(char::from(byte)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin1_bytes_and_the_windows_specific_ones_are_decoded() {
        let (text, encoding) = decode(b"Sparkasse \xDCbung \x96 Gr\xFC\xDFe \x80").unwrap();
        assert_eq!(text, "Sparkasse Übung – Grüße €");
        assert_eq!(encoding, Encoding::Windows1252);
    }

    #[test]
    fn utf8_is_recognised_with_and_without_byte_order_mark() {
        assert_eq!(decode("Übung".as_bytes()).unwrap(), ("Übung".to_owned(), Encoding::Utf8));
        assert_eq!(decode(b"\xEF\xBB\xBF\xC3\x9Cbung").unwrap(), ("Übung".to_owned(), Encoding::Utf8));
        assert_eq!(decode(b"plain").unwrap().1, Encoding::Utf8);
    }

    #[test]
    fn undefined_bytes_and_broken_utf8_after_a_byte_order_mark_are_refused() {
        for (offset, byte) in [0x81u8, 0x8D, 0x8F, 0x90, 0x9D].into_iter().enumerate() {
            let mut data = vec![b'a'; offset];
            data.push(byte);
            assert_eq!(decode(&data), Err(EncodingError::Undefined(offset)), "{byte:#x}");
        }
        assert_eq!(decode(b"\xEF\xBB\xBFab\xFC"), Err(EncodingError::InvalidUtf8(5)));
    }

    #[test]
    fn every_defined_byte_decodes_to_one_character() {
        let defined: Vec<u8> = (0..=255u8).filter(|byte| ![0x81, 0x8D, 0x8F, 0x90, 0x9D].contains(byte)).collect();
        let (text, _) = decode(&defined).unwrap();
        assert_eq!(text.chars().count(), defined.len());
    }
}
