//! The text of an MT document: decoding the bytes, splitting them into
//! lines, and the character set of the fields.
//!
//! MT940 and the securities messages share it: the DFÜ agreement ([DK
//! 8.1] "Character Set") and FinTS "Finanzdatenformate" ([Datenformate C]
//! "Zeichensatz") both extend the SWIFT set by the upper half of ISO 8859-1,
//! and FinTS sends ISO 8859-1.

use std::borrow::Cow;

/// How the text of an MT document is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Encoding {
    /// UTF-8 if the document is valid UTF-8, ISO 8859-1 otherwise.
    #[default]
    Guess,
    /// ISO 8859-1, as within FinTS.
    Latin1,
    /// UTF-8.
    Utf8,
}

impl Encoding {
    /// The encoding [`Encoding::Guess`] takes for `document`, so that a
    /// caller can see and record it: UTF-8 where the bytes (after a byte
    /// order mark) are valid UTF-8, ISO 8859-1 otherwise. Within FinTS
    /// both occur: the standard says ISO 8859-1, some banks send UTF-8.
    pub fn guess(document: &[u8]) -> Self {
        let without_bom = document.strip_prefix(BOM).unwrap_or(document);
        if std::str::from_utf8(without_bom).is_ok() { Self::Utf8 } else { Self::Latin1 }
    }
}

/// The byte order mark of UTF-8, which some exports put first.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The document as text. Guessing takes UTF-8 where the bytes are valid
/// UTF-8 and ISO 8859-1 otherwise; a known encoding is applied as it is,
/// with U+FFFD for bytes that are not valid UTF-8 (the fields that contain
/// one are reported, see [`is_allowed`]).
pub(crate) fn decode(document: &[u8], encoding: Encoding) -> Cow<'_, str> {
    let without_bom = document.strip_prefix(BOM).unwrap_or(document);
    match encoding {
        Encoding::Latin1 => Cow::Owned(latin1(document)),
        Encoding::Utf8 => String::from_utf8_lossy(without_bom),
        Encoding::Guess => match std::str::from_utf8(without_bom) {
            Ok(text) => Cow::Borrowed(text),
            Err(_) => Cow::Owned(latin1(document)),
        },
    }
}

/// ISO 8859-1: every byte is the code point of the same number.
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

/// Whether `character` may appear in the text of a field: the SWIFT
/// character set extended by the upper half of ISO 8859-1, without the
/// braces, which delimit SWIFT blocks ([DK 8.1] "Character Set";
/// [Datenformate C] "Zeichensatz": "Die geschweiften Klammern … dürfen aber
/// nicht im Text einer Nachricht … verwendet werden").
pub(crate) fn is_allowed(character: char) -> bool {
    matches!(character, ' '..='~' | '\u{A0}'..='\u{FF}') && !matches!(character, '{' | '}')
}

/// One line of the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    /// The line number, counted from one.
    pub number: u32,
    /// The text, without its line end.
    pub text: &'a str,
    /// Whether the line was ended by a line end other than CR LF: a line
    /// feed alone, or the `@@` of older FinTS servers.
    pub odd_end: bool,
}

/// The lines of a document, in order. Lines are separated by CR LF ([DK
/// 8.1] rule 4); a line feed alone is read as a line end as well, and so is
/// `@@` in a document without any line feed.
#[derive(Debug, Clone)]
pub(crate) struct Lines<'a> {
    rest: Option<&'a str>,
    number: u32,
    at_signs: bool,
}

impl<'a> Lines<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let at_signs = !text.contains('\n') && text.contains("@@");
        Self { rest: Some(text), number: 0, at_signs }
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Line<'a>> {
        let rest = self.rest?;
        self.number = self.number.saturating_add(1);
        let separator = if self.at_signs { "@@" } else { "\n" };
        let (raw, next) = match rest.split_once(separator) {
            Some((raw, next)) => (raw, Some(next)),
            None => (rest, None),
        };
        self.rest = next;
        let ended = next.is_some();
        let (text, odd_end) = match raw.strip_suffix('\r') {
            Some(text) => (text, false),
            None => (raw, ended),
        };
        Some(Line { number: self.number, text, odd_end })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<(u32, &str, bool)> {
        Lines::new(text).map(|line| (line.number, line.text, line.odd_end)).collect()
    }

    #[test]
    fn lines_end_with_cr_lf_and_odd_ends_are_marked() {
        assert_eq!(lines("\r\n:20:X\r\n-"), [(1, "", false), (2, ":20:X", false), (3, "-", false)]);
        assert_eq!(lines(":20:X\n:25:Y\r\n"), [(1, ":20:X", true), (2, ":25:Y", false), (3, "", false)]);
        assert_eq!(lines("@@:20:X@@-@@"), [(1, "", true), (2, ":20:X", true), (3, "-", true), (4, "", false)]);
        // With line feeds, `@@` is text.
        assert_eq!(lines("a@@b\r\n"), [(1, "a@@b", false), (2, "", false)]);
    }

    #[test]
    fn the_guess_can_be_asked_for() {
        assert_eq!(Encoding::guess(b"M\xC3\xBCller"), Encoding::Utf8);
        assert_eq!(Encoding::guess(b"M\xFCller"), Encoding::Latin1);
        assert_eq!(Encoding::guess(b"\xEF\xBB\xBF:20:"), Encoding::Utf8);
    }

    #[test]
    fn the_encoding_is_guessed_from_the_bytes() {
        assert_eq!(decode(b"M\xC3\xBCller", Encoding::Guess), "Müller");
        assert_eq!(decode(b"M\xFCller", Encoding::Guess), "Müller");
        assert_eq!(decode(b"\xEF\xBB\xBF:20:", Encoding::Guess), ":20:");
        assert_eq!(decode(b"M\xC3\xBCller", Encoding::Latin1), "MÃ¼ller");
        assert_eq!(decode(b"M\xFCller", Encoding::Utf8), "M\u{fffd}ller");
    }

    #[test]
    fn the_character_set_is_swift_with_the_upper_half_of_latin_1() {
        for allowed in "aZ09 /-?:().,'+@&*!\"#$%;<=>[]^_`|~äöüßÄÖÜ\u{a0}ÿ".chars() {
            assert!(is_allowed(allowed), "{allowed:?}");
        }
        for refused in "{}\t\r\n\u{7f}\u{80}\u{9f}€\u{fffd}".chars() {
            assert!(!is_allowed(refused), "{refused:?}");
        }
    }
}
