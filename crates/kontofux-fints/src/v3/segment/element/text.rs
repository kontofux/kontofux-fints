//! Text formats: `an`, `txt` and tokens the client echoes
//! (Formals B.4.1, B.4.2).

use super::{Element, ElementError, Format, Tolerated, owned_text, text_bytes};
use crate::compat::DeviationKind;
use crate::types::{InvalidReason, InvalidValue};
use crate::v3::wire::RawValue;

/// Whether `c` belongs to the FinTS basic character set of a format: ISO
/// 8859-1 without control characters, and for `txt` with CR and LF
/// (Formals B.1, B.4.1). Characters above U+00FF only occur in text a bank
/// sent in UTF-8, which is tolerated as a deviation.
fn allowed(c: char, line_breaks: bool) -> bool {
    let code = u32::from(c);
    (line_breaks && (c == '\r' || c == '\n')) || (code >= 0x20 && !(0x7F..=0x9F).contains(&code))
}

/// Characters of ISO 8859-1 that are no control characters, 1 to `max` of
/// them. `line_breaks` additionally allows CR and LF (format `txt`).
pub(crate) fn check_characters(
    what: &'static str,
    value: &str,
    max: usize,
    line_breaks: bool,
) -> Result<(), InvalidValue> {
    if value.is_empty() {
        return Err(InvalidValue::new(what, InvalidReason::Empty));
    }
    if !line_breaks && (value.starts_with(' ') || value.ends_with(' ')) {
        // [Formals B.4.1] an `an` value is sent without leading and trailing
        // blanks; a `txt` value is kept exactly (its lines may be indented).
        return Err(InvalidValue::new(what, InvalidReason::InvalidCharacter));
    }
    if value.chars().any(|c| u32::from(c) > 0xFF || !allowed(c, line_breaks)) {
        return Err(InvalidValue::new(what, InvalidReason::InvalidCharacter));
    }
    if value.chars().count() > max {
        return Err(InvalidValue::new(what, InvalidReason::TooLong { max }));
    }
    Ok(())
}

/// The text, if `bytes` are UTF-8 rather than ISO 8859-1.
///
/// Both readings of non-ASCII bytes can be valid, so the decision follows
/// what a bank that sends UTF-8 produces (German words):
///
/// - Valid UTF-8 that contains bytes 0x80 to 0x9F, which are control
///   characters in ISO 8859-1 and never part of FinTS text (`ß`, `€`, `Ä`,
///   `Ö`, `Ü` in UTF-8), is UTF-8.
/// - Otherwise valid UTF-8 is UTF-8 only if every non-ASCII character it
///   reads as is a Latin-1 letter next to an ASCII letter: `ausgef\xC3\xBChrt`
///   reads as "ausgeführt"; ISO 8859-1 text such as `Ã§` stays as it is.
fn as_utf8(bytes: &[u8]) -> Option<&str> {
    if bytes.is_ascii() {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    if bytes.iter().any(|byte| (0x80..=0x9F).contains(byte)) {
        return Some(text);
    }
    let letter = |c: char| matches!(u32::from(c), 0xC0..=0xFF) && c != '×' && c != '÷';
    let chars: Vec<char> = text.chars().collect();
    let plausible = chars.iter().enumerate().filter(|(_, c)| !c.is_ascii()).all(|(index, &c)| {
        let beside = |offset: Option<usize>| offset.and_then(|at| chars.get(at)).is_some_and(char::is_ascii_alphabetic);
        letter(c) && (beside(index.checked_sub(1)) || beside(index.checked_add(1)))
    });
    plausible.then_some(text)
}

/// Reads a text value of at most `max` characters meant to be shown or
/// interpreted, tolerantly: text in UTF-8 (see [`as_utf8`]) is read as such
/// and named [`DeviationKind::Utf8InText`]; characters outside the format's
/// set are made readable ([`readable`]) and named
/// [`DeviationKind::InvalidCharacter`]; a value above `max` is kept and
/// named [`DeviationKind::LengthExceeded`].
pub(crate) fn read_text(
    value: &RawValue<'_>,
    max: usize,
    line_breaks: bool,
) -> Result<Tolerated<String>, ElementError> {
    let bytes = text_bytes(value)?;
    let mut text = match as_utf8(bytes) {
        Some(text) => Tolerated::clean(text.to_owned()).with(DeviationKind::Utf8InText),
        None => Tolerated::clean(crate::text::from_latin1(bytes)),
    };
    if !text.value.chars().all(|c| allowed(c, line_breaks)) {
        text = text.map(|value| readable(&value)).with(DeviationKind::InvalidCharacter);
    }
    if text.value.chars().count() > max {
        text = text.with(DeviationKind::LengthExceeded);
    }
    Ok(text)
}

/// Reads an opaque value the client sends back unchanged (a touchdown
/// point, a dialog or system id, an order reference): byte by byte as ISO
/// 8859-1, without the UTF-8 reading of [`read_text`], so that writing it
/// gives the bank exactly the bytes it sent. A
/// control character is kept as it is and named
/// [`DeviationKind::InvalidCharacter`], a value above `max` is kept and
/// named [`DeviationKind::LengthExceeded`].
pub(crate) fn read_token(value: &RawValue<'_>, max: usize) -> Result<Tolerated<String>, ElementError> {
    let bytes = text_bytes(value)?;
    let mut token = Tolerated::clean(crate::text::from_latin1(bytes));
    if !token.value.chars().all(|c| allowed(c, false)) {
        token = token.with(DeviationKind::InvalidCharacter);
    }
    if token.value.chars().count() > max {
        token = token.with(DeviationKind::LengthExceeded);
    }
    Ok(token)
}

/// Text with the characters outside the basic character set replaced by
/// what the bank meant: line breaks and tabs stay, the bytes 0x80 to 0x9F
/// (control characters in ISO 8859-1, never FinTS text) are read as
/// Windows-1252, which banks use for `€` and typographic quotes, and any
/// other control character becomes U+FFFD, so that nothing invisible
/// reaches a display or a terminal.
fn readable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\r' | '\n' | '\t' => c,
            _ if allowed(c, false) => c,
            _ => windows_1252(c).unwrap_or(char::REPLACEMENT_CHARACTER),
        })
        .collect()
}

/// The Windows-1252 character of a code point 0x80 to 0x9F; `None` for the
/// five that Windows-1252 leaves undefined and for any other code point.
fn windows_1252(c: char) -> Option<char> {
    const TABLE: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', //
        '\0', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    let index = u32::from(c).checked_sub(0x80).and_then(|index| usize::try_from(index).ok())?;
    TABLE.get(index).copied().filter(|&mapped| mapped != '\0')
}

/// The strict reading of a tolerated text: each deviation is its error.
pub(crate) fn strict<T>(value: Tolerated<T>, max: usize) -> Result<T, ElementError> {
    let first = value.deviations().next();
    match first {
        None => Ok(value.into_value()),
        Some(DeviationKind::Utf8InText) => Err(ElementError::Utf8),
        Some(DeviationKind::InvalidCharacter) => Err(ElementError::InvalidCharacter),
        Some(_) => Err(ElementError::TooLong { max }),
    }
}

/// Writes text of at most `max` characters as ISO 8859-1.
pub(crate) fn write_text(text: &str, max: usize) -> Result<RawValue<'static>, ElementError> {
    if text.chars().count() > max {
        return Err(ElementError::TooLong { max });
    }
    owned_text(text)
}

/// An alphanumeric value of at most `N` characters (`an ..N`). `Debug`
/// prints its length only: free text from a bank can name the user, a
/// payee or an amount; a table row marked `public` shows it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct An<const N: usize>(String);

impl<const N: usize> std::fmt::Debug for An<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "An(<{} chars>)", self.0.chars().count())
    }
}

impl<const N: usize> An<N> {
    /// Validates: 1 to `N` characters of ISO 8859-1, no control characters.
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        check_characters("alphanumeric value", value, N, false)?;
        Ok(Self(value.to_owned()))
    }

    /// The value.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The value cut to its first `N` characters: for the one place where
    /// the standard asks to cut instead of refusing (Formals E.3, an IBAN
    /// of 35 characters in HIUPD).
    pub(crate) fn truncated(mut self) -> Self {
        if let Some((index, _)) = self.0.char_indices().nth(N) {
            self.0.truncate(index);
        }
        self
    }
}

impl<const N: usize> Element for An<N> {
    const FORMAT: Format = Format::Alphanumeric;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        strict(Self::decode_tolerant(value)?, N)
    }

    fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
        Ok(read_text(value, N, false)?.map(Self))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        write_text(&self.0, N)
    }
}

/// An opaque `an ..N` value that the client sends back unchanged, for
/// example the order reference ("Auftragsreferenz") of a TAN process. Read
/// byte by byte, without the UTF-8 reading of [`An`], so that it is written back exactly as
/// received.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Token<const N: usize>(String);

impl<const N: usize> Token<N> {
    /// Validates: 1 to `N` characters of ISO 8859-1, no control characters.
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        check_characters("token", value, N, false)?;
        Ok(Self(value.to_owned()))
    }

    /// The value.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const N: usize> std::fmt::Debug for Token<N> {
    /// Prints the length only: a bank's reference can name the user's
    /// order.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Token(<{} chars>)", self.0.chars().count())
    }
}

impl<const N: usize> Element for Token<N> {
    const FORMAT: Format = Format::Alphanumeric;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        strict(Self::decode_tolerant(value)?, N)
    }

    fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
        Ok(read_token(value, N)?.map(Self))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        write_text(&self.0, N)
    }
}

/// A text of at most `N` characters (`txt ..N`): like [`An`], with line
/// breaks. Kept exactly, leading and trailing blanks included. `Debug`
/// prints its length only, like [`An`].
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Txt<const N: usize>(String);

impl<const N: usize> std::fmt::Debug for Txt<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Txt(<{} chars>)", self.0.chars().count())
    }
}

impl<const N: usize> Txt<N> {
    /// Validates: 1 to `N` characters of ISO 8859-1, no control characters
    /// other than CR and LF.
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        check_characters("text value", value, N, true)?;
        Ok(Self(value.to_owned()))
    }

    /// The value.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const N: usize> Element for Txt<N> {
    const FORMAT: Format = Format::Text;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        strict(Self::decode_tolerant(value)?, N)
    }

    fn decode_tolerant(value: &RawValue<'_>) -> Result<Tolerated<Self>, ElementError> {
        Ok(read_text(value, N, true)?.map(Self))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        write_text(&self.0, N)
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use crate::types::{Iban, Touchdown, UserId};

    fn text(bytes: &[u8]) -> RawValue<'_> {
        RawValue::Text(Cow::Borrowed(bytes))
    }

    #[test]
    fn utf_8_and_overlong_text_are_both_named() {
        let read = read_text(&text("Grüße".as_bytes()), 3, false).unwrap();
        let kinds: Vec<_> = read.deviations().collect();
        assert_eq!(kinds, [DeviationKind::Utf8InText, DeviationKind::LengthExceeded]);
        assert_eq!(read.into_value(), "Grüße");
    }

    #[test]
    fn latin_1_text_that_is_not_utf_8_is_read_as_latin_1() {
        let read = read_text(&text(b"Gr\xFC\xDFe"), 10, false).unwrap();
        assert!(read.is_clean());
        assert_eq!(read.into_value(), "Grüße");
    }

    #[test]
    fn latin_1_text_that_happens_to_be_utf_8_stays_latin_1() {
        for latin1 in [&b"\xC3\xA7"[..], b"x \xC3\xA7", b"\xCA\xB32"] {
            let read = read_text(&text(latin1), 10, false).unwrap();
            assert!(read.is_clean(), "{latin1:?}");
        }
        assert!(as_utf8("100 €".as_bytes()).is_some());
        assert!(as_utf8("Überweisung".as_bytes()).is_some());
    }

    #[test]
    fn control_characters_are_made_readable_tolerantly() {
        // One stray byte must not make the segment
        // unreadable; it is named and made visible instead.
        let read = read_text(&text(b"a\x00b\x80c\x81\td\r\ne"), 20, false).unwrap();
        assert_eq!(read.deviations().collect::<Vec<_>>(), [DeviationKind::InvalidCharacter]);
        assert_eq!(read.into_value(), "a\u{FFFD}b€c\u{FFFD}\td\r\ne");
    }

    #[test]
    fn control_characters_are_refused_strictly() {
        assert_eq!(An::<10>::decode(&text(b"a\x00b")), Err(ElementError::InvalidCharacter));
        assert_eq!(Txt::<10>::decode(&text(b"a\x85b")), Err(ElementError::InvalidCharacter));
    }

    #[test]
    fn tokens_keep_their_bytes() {
        // A value the client echoes is never read as UTF-8.
        let read = Touchdown::decode_tolerant(&text("Grün".as_bytes())).unwrap();
        assert!(read.is_clean());
        assert_eq!(read.into_value().encode().unwrap().as_bytes(), "Grün".as_bytes());
        let control = Touchdown::decode_tolerant(&text(b"a\x01b")).unwrap();
        assert_eq!(control.deviations().collect::<Vec<_>>(), [DeviationKind::InvalidCharacter]);
        assert_eq!(control.into_value().encode().unwrap().as_bytes(), b"a\x01b");
    }

    #[test]
    fn an_overlong_value_is_kept_tolerantly_and_refused_strictly() {
        assert_eq!(An::<3>::decode_tolerant(&text(b"abcd")).unwrap().into_value().as_str(), "abcd");
        assert_eq!(An::<3>::decode(&text(b"abcd")), Err(ElementError::TooLong { max: 3 }));
        let overlong = An::<3>::decode_tolerant(&text(b"abcd")).unwrap().into_value();
        assert_eq!(overlong.encode(), Err(ElementError::TooLong { max: 3 }));
        assert_eq!(overlong.truncated().as_str(), "abc");
    }

    #[test]
    fn identifiers_are_written_as_they_are() {
        let user = UserId::new("Müller").unwrap();
        assert_eq!(user.encode().unwrap().as_bytes(), b"M\xFCller");
        let iban = Iban::parse("DE89370400440532013000").unwrap();
        assert_eq!(Iban::decode(&iban.encode().unwrap()), Ok(iban));
        assert!(Iban::decode(&text(b"DE00370400440532013000")).is_err());
    }
}
