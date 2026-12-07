//! What the readers of the SWIFT MT messages share: decoding the bytes
//! ([`text`]), splitting them into messages and fields ([`lexer`]), the
//! number format `d` ([`values`]), and the loop over the messages of a
//! document within [`Limits`] ([`read`]).
//!
//! MT940/MT942 ([`crate::mt940`]) and the securities messages (MT 535,
//! MT 536, MT 513, MT 515 and the copy of an MT 502) have the same syntax:
//! fields introduced by a tag on a line of their own, separated by CR LF,
//! messages ended by CR LF `-` ([DK 8.1] rules 4 to 7, [Datenformate C]
//! "Allgemeine Syntaxvereinbarungen"), and the same character set.

pub(crate) mod lexer;
pub(crate) mod text;
pub(crate) mod values;

pub use self::text::Encoding;

use self::lexer::{Lexer, Message, MessageStart};
use crate::diag::{LimitKind, Limits, Read, ReadError, Recorder};

/// Reads every message of `document` with `each`, bounded by `limits`: the
/// length before anything is decoded, then the number of messages, the
/// length of a field (in the lexer) and the diagnostics kept.
///
/// `starts_message` names the field that starts a message, so that a
/// message whose end marker is missing ends where the next one starts.
pub(crate) fn read<T>(
    document: &[u8],
    encoding: Encoding,
    limits: &Limits,
    starts_message: MessageStart,
    mut each: impl FnMut(Message<'_>, &mut Recorder) -> Result<T, ReadError>,
) -> Result<Read<Vec<T>>, ReadError> {
    if document.len() > limits.max_len {
        return Err(ReadError::TooLarge(LimitKind::Len));
    }
    let text = text::decode(document, encoding);
    let mut recorder = Recorder::new(limits);
    let mut lexer = Lexer::new(&text, limits, starts_message);
    let mut values = Vec::new();
    loop {
        // Findings of the lexer belong to the message it is reading.
        recorder.at_statement(values.len());
        let Some(message) = lexer.next_message(&mut recorder)? else { break };
        if values.len() >= limits.max_statements {
            return Err(ReadError::TooLarge(LimitKind::Statements));
        }
        values.push(each(message, &mut recorder)?);
    }
    Ok(recorder.finish(values))
}

/// Counts what a document holds against [`Limits::max_entries`]: the
/// entries of a statement, the positions, transactions, partial fills and
/// amounts of the securities messages.
#[derive(Debug)]
pub(crate) struct EntryCount {
    count: usize,
    max: usize,
}

impl EntryCount {
    pub(crate) fn new(limits: &Limits) -> Self {
        Self { count: 0, max: limits.max_entries }
    }

    /// Counts one more; [`ReadError::TooLarge`] beyond the bound.
    pub(crate) fn add(&mut self) -> Result<(), ReadError> {
        self.count = self.count.saturating_add(1);
        if self.count > self.max {
            return Err(ReadError::TooLarge(LimitKind::Entries));
        }
        Ok(())
    }
}
