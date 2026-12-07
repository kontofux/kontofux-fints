//! The text of an XML document: its declared encoding, the characters XML
//! allows, and line numbers.

use std::borrow::Cow;

use quick_xml::events::Event;

use crate::diag::ReadError;

/// The byte order mark of UTF-8.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The document as UTF-8, by the encoding its declaration names: UTF-8
/// (also where it names none, or starts with a byte order mark) as it is,
/// US-ASCII as UTF-8 (a subset), ISO 8859-1 converted (every byte is the
/// code point of the same number). Any other encoding is
/// [`ReadError::UnsupportedEncoding`] with the declared name: the readers
/// do not guess what the bytes mean.
pub(crate) fn utf8(document: &[u8]) -> Result<Cow<'_, [u8]>, ReadError> {
    if document.starts_with(BOM) {
        return Ok(Cow::Borrowed(document));
    }
    let Some(name) = declared_encoding(document) else { return Ok(Cow::Borrowed(document)) };
    match name.to_ascii_uppercase().as_str() {
        "UTF-8" | "UTF8" | "US-ASCII" | "ASCII" => Ok(Cow::Borrowed(document)),
        "ISO-8859-1" | "ISO_8859-1" | "ISO8859-1" | "LATIN1" | "LATIN-1" => {
            let text: String = document.iter().map(|&byte| char::from(byte)).collect();
            Ok(Cow::Owned(text.into_bytes()))
        }
        _ => Err(ReadError::UnsupportedEncoding(name)),
    }
}

/// The encoding the XML declaration at the start of `document` names.
fn declared_encoding(document: &[u8]) -> Option<String> {
    if !document.starts_with(b"<?xml") {
        return None;
    }
    let mut reader = quick_xml::Reader::from_reader(document);
    let Ok(Event::Decl(declaration)) = reader.read_event() else { return None };
    let name = declaration.encoding()?.ok()?;
    Some(String::from_utf8_lossy(&name).into_owned())
}

/// Whether `text` has only characters of the XML 1.0 production `Char`: no
/// control characters but tab, line feed and carriage return, no
/// surrogates (which a `str` cannot hold), no U+FFFE and U+FFFF.
pub(crate) fn is_xml_text(text: &str) -> bool {
    text.chars().all(|character| {
        matches!(character, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
    })
}

/// Counts the lines of a document up to a position, continuing where the
/// last count stopped, so that counting along a document is linear.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Lines {
    counted: usize,
    line: u32,
}

impl Lines {
    /// The line, counted from one, of the byte at `position` of `document`.
    /// Positions before the last one asked for count from the start again.
    pub(crate) fn at(&mut self, document: &[u8], position: usize) -> u32 {
        if position < self.counted {
            *self = Self::default();
        }
        let end = position.min(document.len());
        let newlines = document.get(self.counted..end).unwrap_or_default().iter().filter(|&&byte| byte == b'\n');
        self.line = self.line.saturating_add(u32::try_from(newlines.count()).unwrap_or(u32::MAX));
        self.counted = end.max(self.counted);
        self.line.saturating_add(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_declared_encoding_is_honoured_or_refused_by_name() {
        let utf8_document = "<?xml version='1.0' encoding='UTF-8'?><a>ü</a>".as_bytes();
        assert_eq!(utf8(utf8_document), Ok(Cow::Borrowed(utf8_document)));
        assert_eq!(utf8(b"<a/>"), Ok(Cow::Borrowed(&b"<a/>"[..])));
        let latin1 = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>M\xFCller</a>";
        assert_eq!(
            utf8(latin1).unwrap().as_ref(),
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>Müller</a>".as_bytes()
        );
        assert_eq!(
            utf8(b"<?xml version='1.0' encoding='windows-1252'?><a/>"),
            Err(ReadError::UnsupportedEncoding("windows-1252".to_owned()))
        );
    }

    #[test]
    fn control_characters_and_noncharacters_are_not_xml_text() {
        assert!(is_xml_text("Müller & Söhne\t\r\n\u{10FFFF}"));
        for refused in ["\u{1}", "\u{1B}[31m", "\u{0}", "\u{FFFE}", "\u{FFFF}", "\u{7}"] {
            assert!(!is_xml_text(refused), "{refused:?}");
        }
    }

    #[test]
    fn lines_are_counted_along_the_document() {
        let document = b"a\nb\nc\nd";
        let mut lines = Lines::default();
        assert_eq!((lines.at(document, 0), lines.at(document, 2), lines.at(document, 6)), (1, 2, 4));
        assert_eq!(lines.at(document, 1), 1);
        assert_eq!(lines.at(document, 99), 4);
    }
}
