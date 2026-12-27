//! The structure of an MT document: messages, each a sequence of fields
//! introduced by a tag such as `:61:` ([DK 8.1] rules 4 to 7; [Datenformate
//! C] "Allgemeine Syntaxvereinbarungen").
//!
//! A message ends with a line that is exactly `-` ([DK 8.1] rule 5), but
//! only where a message, an envelope or the end of the document follows:
//! banks wrap long texts at a fixed width, so that a line of a field may
//! begin with a hyphen (`-11-18`, `- Kurs vom …`), and some put a lone `-`
//! into a text. Such a line continues the field and is reported, rather
//! than cut the statement in two (hbci4java and AqBanking read it so).
//! Each document begins with a CR LF ([DK 8.1] rule 6). Where a bank leaves
//! it out and sends several, joined with nothing between them, the end
//! marker of one and the first field of the next are one line (`-:20:…`):
//! the end and the start they are, but only where the field after it is one
//! that follows the start of a message, so that such a line in a text stays
//! text.
//! SWIFT envelopes of exported files (`{1:…}{2:…}{4:` … `-}`) are taken
//! off.

use super::text::{Line, Lines};
use crate::diag::{DiagnosticKind, LimitKind, Limits, ReadError, Recorder};

/// One field: its tag and the lines of its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field<'a> {
    /// The tag with its colons: `:61:`.
    pub tag: &'a str,
    /// The line the field starts on.
    pub line: u32,
    /// The content: the rest of the first line, then each further line.
    pub lines: Vec<&'a str>,
    /// The length of the content in bytes.
    pub len: usize,
}

impl<'a> Field<'a> {
    /// The first line of the content.
    pub fn first(&self) -> &'a str {
        self.lines.first().copied().unwrap_or("")
    }

    /// The content, its lines joined by `separator`.
    pub fn joined(&self, separator: &str) -> String {
        self.lines.join(separator)
    }
}

/// How a message of a format starts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MessageStart {
    /// Whether a field starts a new message, by its tag and the rest of its
    /// first line: a message whose end marker is missing ends where the
    /// next one starts (`:20:` of an MT940, `:16R:GENL` of an MT 5xx).
    pub starts: fn(tag: &str, rest: &str) -> bool,
    /// The tags of which one is the second field of every message.
    pub second: &'static [&'static str],
}

/// One message: the fields between two end markers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Message<'a> {
    pub fields: Vec<Field<'a>>,
}

/// Splits a document into messages, one at a time.
#[derive(Debug)]
pub(crate) struct Lexer<'a> {
    lines: Lines<'a>,
    /// A line read ahead: the `:20:` of a message whose predecessor had no
    /// end marker.
    pending: Option<Line<'a>>,
    start: MessageStart,
    max_text_len: usize,
    seen_field: bool,
    reported_line_end: bool,
    last_line: u32,
}

impl<'a> Lexer<'a> {
    /// A lexer of `text`, whose messages start as `start` says.
    pub(crate) fn new(text: &'a str, limits: &Limits, start: MessageStart) -> Self {
        Self {
            lines: Lines::new(text),
            pending: None,
            start,
            max_text_len: limits.max_text_len,
            seen_field: false,
            reported_line_end: false,
            last_line: 0,
        }
    }

    /// The next message; `None` at the end of the document.
    pub(crate) fn next_message(&mut self, recorder: &mut Recorder) -> Result<Option<Message<'a>>, ReadError> {
        let mut message = Message::default();
        while let Some(mut line) = self.next_line(recorder) {
            if let Some(start) = self.glued(line.text, &self.lines) {
                // [DK 8.1] rule 6: the next document lacks its CR LF.
                recorder.report(DiagnosticKind::Structure, Some(line.number), "-");
                line.text = start;
                if !message.fields.is_empty() {
                    self.pending = Some(line);
                    return Ok(Some(message));
                }
            }
            match self.boundary(&mut line, &message, recorder) {
                Boundary::End => return Ok(Some(message)),
                Boundary::Skip => continue,
                Boundary::Content => {}
            }
            match tag(line.text) {
                Some((tag, rest)) if !message.fields.is_empty() && (self.start.starts)(tag, rest) => {
                    // [DK 8.1] rule 5: the previous message lacks its end.
                    recorder.report(DiagnosticKind::Structure, Some(line.number), "-");
                    self.pending = Some(line);
                    return Ok(Some(message));
                }
                Some((tag, rest)) => {
                    self.seen_field = true;
                    message.fields.push(Field { tag, line: line.number, lines: vec![rest], len: rest.len() });
                }
                None => self.continue_field(&mut message, line, recorder)?,
            }
            if let Some(field) = message.fields.last() {
                self.check_length(field)?;
            }
        }
        if message.fields.is_empty() {
            return Ok(None);
        }
        // [DK 8.1] rule 5: the last message lacks its end marker.
        recorder.report(DiagnosticKind::Structure, Some(self.last_line), "-");
        Ok(Some(message))
    }

    /// What `line` is: the end of the message, nothing (a blank line, an
    /// envelope, a separator before the first field), or content, of which
    /// an envelope header is taken off. A line inside a field that starts
    /// with a hyphen is content, reported.
    fn boundary(&self, line: &mut Line<'a>, message: &Message<'a>, recorder: &mut Recorder) -> Boundary {
        match envelope(line.text) {
            Envelope::None => {}
            Envelope::Start(rest) => line.text = rest,
            Envelope::End if message.fields.is_empty() => return Boundary::Skip,
            Envelope::End => return Boundary::End,
        }
        let text = line.text.trim_end();
        if text.trim_start().is_empty() {
            return Boundary::Skip;
        }
        if text.starts_with('-') {
            if message.fields.is_empty() {
                return Boundary::Skip;
            }
            if text == "-" && self.message_follows() {
                return Boundary::End;
            }
            // A hyphen at the start of a line of text: [DK 8.1] rule 7
            // forbids it, but the line belongs to the field.
            recorder.report(DiagnosticKind::Structure, Some(line.number), "-");
        }
        Boundary::Content
    }

    /// Whether what follows the current line is the end of the document, the
    /// start of a message or of an envelope, or another end marker: then a
    /// `-` line ends the message.
    fn message_follows(&self) -> bool {
        let mut rest = self.lines.clone();
        let Some(line) = rest.find(|line| !line.text.trim().is_empty()) else { return true };
        let text = line.text.trim_end();
        text == "-"
            || !matches!(envelope(text), Envelope::None)
            || tag(text).is_some_and(|(tag, rest)| (self.start.starts)(tag, rest))
            || self.glued(text, &rest).is_some()
    }

    /// The start of a message right behind an end marker on the same line,
    /// `text`: the line without the marker. `after` are the lines after it.
    fn glued(&self, text: &'a str, after: &Lines<'a>) -> Option<&'a str> {
        let start = text.strip_prefix('-')?;
        let (first, rest) = tag(start)?;
        if !(self.start.starts)(first, rest) {
            return None;
        }
        let next = after.clone().find(|line| !line.text.trim().is_empty())?;
        let (second, _) = tag(next.text)?;
        self.start.second.contains(&second).then_some(start)
    }

    /// The next line, reporting the first odd line end of the document.
    fn next_line(&mut self, recorder: &mut Recorder) -> Option<Line<'a>> {
        let line = self.pending.take().or_else(|| self.lines.next())?;
        if line.odd_end && !self.reported_line_end {
            self.reported_line_end = true;
            recorder.report(DiagnosticKind::Structure, Some(line.number), "<CR><LF>");
        }
        self.last_line = line.number;
        Some(line)
    }

    /// A line without a tag continues the current field. Before the first
    /// field of the document it means that this is no MT document.
    fn continue_field(
        &self,
        message: &mut Message<'a>,
        line: Line<'a>,
        recorder: &mut Recorder,
    ) -> Result<(), ReadError> {
        if !self.seen_field {
            return Err(ReadError::NotRecognised);
        }
        match message.fields.last_mut() {
            Some(field) => {
                field.len = field.len.saturating_add(line.text.len());
                field.lines.push(line.text);
            }
            None => recorder.report(DiagnosticKind::Structure, Some(line.number), ""),
        }
        Ok(())
    }

    /// Bounds the content of a field by [`Limits::max_text_len`].
    fn check_length(&self, field: &Field<'_>) -> Result<(), ReadError> {
        if field.len > self.max_text_len {
            return Err(ReadError::TooLarge(LimitKind::TextLen));
        }
        Ok(())
    }
}

/// What a line is to the message being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Boundary {
    /// The end of the message.
    End,
    /// Nothing of the message.
    Skip,
    /// A field or a line of one.
    Content,
}

/// What a line says about a SWIFT envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Envelope<'a> {
    /// Not part of an envelope.
    None,
    /// The header blocks (`{1:…}{2:…}{3:…}{4:`); the text after `{4:`.
    Start(&'a str),
    /// The end of the text block (`-}`), or a trailer block (`{5:…}`).
    End,
}

/// Recognises the lines of a SWIFT envelope: the header blocks before the
/// text block `{4:`, its end `-}`, the trailer `{5:…}`. Braces are not
/// allowed in the text of a message ([DK 8.1] "Character Set"), so such a
/// line is never content.
fn envelope(line: &str) -> Envelope<'_> {
    let text = line.trim_start();
    if text.starts_with("-}") || text.starts_with("{5:") || text.starts_with('}') {
        return Envelope::End;
    }
    if !(text.starts_with("{1:") || text.starts_with("{2:") || text.starts_with("{3:") || text.starts_with("{4:")) {
        return Envelope::None;
    }
    match text.split_once("{4:") {
        Some((_, rest)) => Envelope::Start(rest),
        None => Envelope::Start(""),
    }
}

/// Splits a line that starts a field into its tag and the rest: a colon,
/// two digits or upper-case letters (`20`, `NS`), an optional letter for
/// the option (`28C`, `60F`), a colon.
pub(crate) fn tag(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    if bytes.first() != Some(&b':') {
        return None;
    }
    let end = (3..=4).find(|&index| bytes.get(index) == Some(&b':'))?;
    let name = bytes.get(1..end)?;
    let code = |byte: &u8| byte.is_ascii_digit() || byte.is_ascii_uppercase();
    let (number, option) = name.split_at(2);
    if !number.iter().all(code) || !option.iter().all(u8::is_ascii_uppercase) {
        return None;
    }
    Some((line.get(..=end)?, line.get(end..)?.get(1..)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: MessageStart = MessageStart { starts: |tag, _| tag == ":20:", second: &[":21:", ":25:"] };

    /// The tags and lines of the fields of one message.
    type Fields<'a> = Vec<(&'a str, Vec<&'a str>)>;

    fn messages(text: &str) -> (Vec<Fields<'_>>, Vec<DiagnosticKind>) {
        let limits = Limits::default();
        let mut recorder = Recorder::new(&limits);
        let mut lexer = Lexer::new(text, &limits, START);
        let mut messages = Vec::new();
        while let Some(message) = lexer.next_message(&mut recorder).unwrap() {
            messages.push(message.fields.into_iter().map(|field| (field.tag, field.lines)).collect());
        }
        let kinds = recorder.finish(()).diagnostics.iter().map(|diagnostic| diagnostic.kind).collect();
        (messages, kinds)
    }

    #[test]
    fn tags_have_two_characters_and_an_optional_option() {
        assert_eq!(tag(":20:STARTUMSE"), Some((":20:", "STARTUMSE")));
        assert_eq!(tag(":28C:42/1"), Some((":28C:", "42/1")));
        assert_eq!(tag(":NS:22X"), Some((":NS:", "22X")));
        assert_eq!(tag(":61:"), Some((":61:", "")));
        for other in ["", ":", ":2:", ":20", "20:", ":2c:", ":28c:", ":28CD:", "?20EREF+", ":ä0:"] {
            assert_eq!(tag(other), None, "{other}");
        }
    }

    #[test]
    fn fields_continue_over_lines_and_messages_end_with_a_hyphen() {
        let (messages, diagnostics) = messages("\r\n:20:A\r\n:86:x\r\ny\r\n-\r\n:20:B\r\n-\r\n");
        assert_eq!(messages, [vec![(":20:", vec!["A"]), (":86:", vec!["x", "y"])], vec![(":20:", vec!["B"])]]);
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn a_missing_end_marker_is_reported_between_and_after_messages() {
        let (messages, diagnostics) = messages(":20:A\r\n:20:B\r\n");
        assert_eq!(messages.len(), 2);
        assert_eq!(diagnostics, [DiagnosticKind::Structure, DiagnosticKind::Structure]);
    }

    #[test]
    fn an_odd_line_end_is_reported_once() {
        let (messages, diagnostics) = messages(":20:A\n:25:B\n-\n");
        assert_eq!(messages.len(), 1);
        assert_eq!(diagnostics, [DiagnosticKind::Structure]);
    }

    #[test]
    fn a_line_starting_with_a_hyphen_continues_its_field() {
        // Wrapped text, mid-statement and in the last field.
        let (messages, diagnostics) = messages(
            ":20:A\r\n:86:Rechnung 2026\r\n-11-18\r\n:62F:x\r\n:86:Info\r\n- Kurs vom 1.12.\r\n-\r\n:20:B\r\n-",
        );
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0][1], (":86:", vec!["Rechnung 2026", "-11-18"]));
        assert_eq!(messages[0][3], (":86:", vec!["Info", "- Kurs vom 1.12."]));
        assert_eq!(diagnostics, [DiagnosticKind::Structure, DiagnosticKind::Structure]);
    }

    #[test]
    fn a_lone_hyphen_inside_a_field_is_text() {
        let (messages, diagnostics) = messages(":20:A\r\n:86:x\r\n-\r\nmore\r\n:61:y\r\n-\r\n\r\n-\r\n");
        assert_eq!(messages, [vec![(":20:", vec!["A"]), (":86:", vec!["x", "-", "more"]), (":61:", vec!["y"])]]);
        assert_eq!(diagnostics, [DiagnosticKind::Structure]);
    }

    #[test]
    fn documents_joined_without_a_line_end_are_messages_of_their_own() {
        // [DK 8.1] rule 6 "begins with a leading <CR><LF>": left out, the
        // end of one document and the start of the next are one line.
        let (read, diagnostics) = messages(":20:A\r\n:25:1\r\n:86:x\r\n-:20:B\r\n:25:2\r\n-:20:C\r\n\r\n:21:3\r\n-");
        let message = |id, tag, value| vec![(":20:", vec![id]), (tag, vec![value])];
        let mut first = message("A", ":25:", "1");
        first.push((":86:", vec!["x"]));
        assert_eq!(read, [first, message("B", ":25:", "2"), message("C", ":21:", "3")]);
        assert_eq!(diagnostics, [DiagnosticKind::Structure, DiagnosticKind::Structure]);
        // After a document with nothing in it, and after an end marker.
        for nothing in ["-", "\r\n-", ":20:A\r\n:25:1\r\n-\r\n-"] {
            let text = format!("{nothing}:20:B\r\n:25:2\r\n-");
            let (read, _) = messages(&text);
            assert_eq!(read.last(), Some(&message("B", ":25:", "2")), "{nothing:?}");
            assert_eq!(read.len(), if nothing.starts_with(':') { 2 } else { 1 }, "{nothing:?}");
        }
    }

    #[test]
    fn a_text_that_looks_like_the_start_of_a_message_does_not_split_its_field() {
        // A purpose of the payer, wrapped by the bank at any place: what
        // follows is more text, the next entry, or the end; never the
        // second field of a message.
        for after in ["more", ":61:y", ":62F:z", ":86:i", "-", "", "-\r\n:20:B\r\n:25:2\r\n-"] {
            let text = format!(":20:A\r\n:25:1\r\n:86:Zug ab 18\r\n-:20:15 Uhr\r\n{after}");
            let (read, _) = messages(&text);
            assert_eq!(&read[0][2].1[..2], ["Zug ab 18", "-:20:15 Uhr"], "{after}");
            assert_eq!(read.len(), if after.contains(":25:") { 2 } else { 1 }, "{after}");
        }
    }

    #[test]
    fn a_swift_envelope_is_taken_off() {
        // Exported files.
        let text = "{1:F01BANKDEFFAXXX0000000000}{2:I940BANKDEFFXXXXN}{4:\r\n:20:A\r\n:86:x\r\n-}{5:{CHK:1}}\r\n\
                    {1:F01BANKDEFFAXXX0000000000}{2:I940BANKDEFFXXXXN}{4:\r\n:20:B\r\n-}";
        let (messages, diagnostics) = messages(text);
        assert_eq!(messages, [vec![(":20:", vec!["A"]), (":86:", vec!["x"])], vec![(":20:", vec!["B"])]]);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }

    #[test]
    fn a_field_longer_than_allowed_is_refused() {
        let limits = Limits { max_text_len: 5, ..Limits::default() };
        let mut recorder = Recorder::new(&limits);
        let mut lexer = Lexer::new(":86:abc\r\ndef\r\n-", &limits, START);
        assert_eq!(lexer.next_message(&mut recorder), Err(ReadError::TooLarge(LimitKind::TextLen)));
    }
}
