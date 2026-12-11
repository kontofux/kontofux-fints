//! One message of an MT940 or MT942 as a [`Statement`]: the fields of
//! [DK 8.2.1] and [DK 8.3.1], in order.

use super::entry::entry;
use super::field61::{self, Field61, Problem};
use super::field86::{self, Field86};
use super::sums::{self, Sum};
use super::values::{self, BalanceValue};
use crate::diag::{DiagnosticKind, LimitKind, Location, ReadError, Recorder, Unreadable};
use crate::model::{Balance, BalanceKind, DateTime, EntryStatus, MoreStatement, Party, Statement, check};
use crate::swift::EntryCount;
use crate::swift::lexer::{Field, Message};
use crate::swift::text::is_allowed;
use crate::types::{Bic, Currency, Iban};

/// An entry before the currency of its message is known, with its `:86:`
/// as long as the entry is open.
#[derive(Debug)]
struct Pending<'a> {
    field61: Field61,
    details: Option<Field<'a>>,
    field86: Option<Field86>,
}

/// What a `:86:` belongs to: the entry of the `:61:` before it, as long as
/// no other known field came in between ([DK 8.2.2]; a field the reader
/// does not know, such as `:NS:`, does not end the entry), or else the
/// statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Current {
    /// The entry of a `:61:` that was read.
    Entry,
    /// A `:61:` that could not be read: its `:86:` goes with it.
    Unreadable,
    /// No entry: a `:86:` is about the statement.
    #[default]
    Statement,
}

/// What the fields of a message say, collected in document order.
#[derive(Debug, Default)]
struct Builder<'a> {
    id: Option<String>,
    sequence: Option<String>,
    account: Option<Party>,
    balances: Vec<BalanceValue>,
    entries: Vec<Pending<'a>>,
    unreadable: Vec<Unreadable>,
    information: Vec<String>,
    interim_report: bool,
    created_at: Option<DateTime>,
    floor_currency: Option<Currency>,
    sums: Vec<Sum<'a>>,
    current: Current,
}

/// Reads one message as a statement.
pub(super) fn statement(
    message: &Message<'_>,
    entries: &mut EntryCount,
    recorder: &mut Recorder,
) -> Result<Statement, ReadError> {
    let mut builder = Builder::default();
    for field in &message.fields {
        if field.lines.iter().any(|line| !line.chars().all(is_allowed)) {
            recorder.report(DiagnosticKind::Charset, Some(field.line), field.tag);
        }
        builder.field(field, entries, recorder)?;
    }
    builder.close(recorder);
    builder.finish(message, recorder)
}

/// The location of `field`, for an error.
fn malformed(tag: &str, line: Option<u32>) -> ReadError {
    ReadError::Malformed(Location::new(line, tag))
}

/// Whether the reader knows the field `tag`.
fn is_known(tag: &str) -> bool {
    matches!(tag, ":20:" | ":21:" | ":13:" | ":13D:" | ":25:" | ":25P:" | ":28:" | ":28C:" | ":34F:" | ":61:" | ":86:")
        || matches!(tag, ":90C:" | ":90D:")
        || values::balance_kind(tag).is_some()
}

impl<'a> Builder<'a> {
    fn field(
        &mut self,
        field: &'a Field<'a>,
        entries: &mut EntryCount,
        recorder: &mut Recorder,
    ) -> Result<(), ReadError> {
        match field.tag {
            ":86:" => {
                return self.information(field, recorder);
            }
            ":61:" => {
                self.close(recorder);
                entries.add()?;
                self.entry(field, recorder);
                return Ok(());
            }
            tag if !is_known(tag) => {
                recorder.report(DiagnosticKind::UnknownField, Some(field.line), tag);
                return Ok(());
            }
            _ => {
                self.close(recorder);
                self.current = Current::Statement;
            }
        }
        let first = field.first().trim();
        match field.tag {
            ":20:" => self.id = Some(first.to_owned()).filter(|id| !id.is_empty()),
            ":13:" | ":13D:" => {
                self.interim_report = true;
                self.created_at = values::date_time(first);
                if self.created_at.is_none() {
                    recorder.report(DiagnosticKind::InvalidDate, Some(field.line), field.tag);
                }
            }
            ":25:" | ":25P:" => self.account = Some(account(first, field.line, recorder)),
            ":28:" | ":28C:" => self.sequence = Some(first.to_owned()).filter(|sequence| !sequence.is_empty()),
            ":34F:" => {
                self.interim_report = true;
                self.floor_currency = self.floor_currency.or_else(|| Currency::new(first.get(..3)?).ok());
            }
            ":90C:" | ":90D:" => self.sums.push(sums::sum(field)),
            tag => self.balance(tag, first, field.line, recorder)?,
        }
        Ok(())
    }

    /// A balance field. One that cannot be read makes the message
    /// malformed: its currency and balances give the entries their meaning.
    fn balance(&mut self, tag: &str, text: &str, line: u32, recorder: &mut Recorder) -> Result<(), ReadError> {
        let Some(kind) = values::balance_kind(tag) else { return Ok(()) };
        let value = values::balance(kind, text).ok_or_else(|| malformed(tag, Some(line)))?;
        let date_problem = match value.date {
            None => true,
            Some(None) => !tag.starts_with(":60"),
            Some(Some((_, clamped))) => clamped,
        };
        if date_problem {
            recorder.report(DiagnosticKind::InvalidDate, Some(line), tag);
        }
        self.balances.push(value);
        Ok(())
    }

    /// `:61:`; an entry that cannot be read is recorded as unreadable.
    fn entry(&mut self, field: &Field<'_>, recorder: &mut Recorder) {
        recorder.at_entry(Some(self.entries.len()));
        match field61::parse(&field.lines) {
            Ok(field61) => {
                let line = Some(field.line);
                if field61.deviations.date {
                    recorder.report(DiagnosticKind::InvalidDate, line, field.tag);
                }
                if field61.deviations.form {
                    recorder.report(DiagnosticKind::Structure, line, field.tag);
                }
                // A value, not a form: the reading may be 100 times too
                // high.
                if field61.deviations.comma {
                    recorder.report(DiagnosticKind::InvalidAmount, line, field.tag);
                }
                if field61.swift.is_none() {
                    recorder.report(DiagnosticKind::MissingField, line, field.tag);
                }
                self.entries.push(Pending { field61, details: None, field86: None });
                self.current = Current::Entry;
            }
            Err(problem) => {
                let reason = match problem {
                    Problem::Amount => DiagnosticKind::InvalidAmount,
                    Problem::Structure => DiagnosticKind::Structure,
                };
                let mut unreadable = recorder.unreadable(reason, Some(field.line), field.tag);
                unreadable.add_content(&written(field), recorder.max_text_len());
                self.unreadable.push(unreadable);
                self.current = Current::Unreadable;
            }
        }
        recorder.at_entry(None);
    }

    /// `:86:`: the details of the open entry, or information on the
    /// statement as a whole ([DK 8.2.2]: the `:86:` after the closing
    /// balance). A second `:86:` of one entry continues the first, and both
    /// are one text for [`Limits::max_text_len`](crate::Limits::max_text_len).
    fn information(&mut self, field: &Field<'a>, recorder: &mut Recorder) -> Result<(), ReadError> {
        match (self.current, self.entries.last_mut()) {
            (Current::Entry, Some(pending)) => match &mut pending.details {
                Some(details) => {
                    recorder.report(DiagnosticKind::Structure, Some(field.line), field.tag);
                    details.lines.extend_from_slice(&field.lines);
                    details.len = details.len.saturating_add(field.len);
                    if details.len > recorder.max_text_len() {
                        return Err(ReadError::TooLarge(LimitKind::TextLen));
                    }
                }
                None => pending.details = Some(field.clone()),
            },
            (Current::Unreadable, _) => {
                if let Some(unreadable) = self.unreadable.last_mut() {
                    unreadable.add_content(&written(field), recorder.max_text_len());
                }
            }
            _ => {
                let lines = field.lines.iter().map(|line| line.trim()).filter(|line| !line.is_empty());
                self.information.extend(lines.map(str::to_owned));
            }
        }
        Ok(())
    }

    /// Ends the open entry: its `:86:` is read now that it is complete.
    fn close(&mut self, recorder: &mut Recorder) {
        let index = self.entries.len().checked_sub(1);
        let Some(pending) = self.entries.last_mut() else { return };
        let Some(details) = pending.details.take() else { return };
        recorder.at_entry(index);
        pending.field86 = Some(field86::parse(&details, recorder));
        recorder.at_entry(None);
    }

    /// The statement, once every field was seen.
    fn finish(self, message: &Message<'_>, recorder: &mut Recorder) -> Result<Statement, ReadError> {
        let line = message.fields.first().map(|field| field.line);
        let id = self.id.ok_or_else(|| malformed(":20:", line))?;
        let account = self.account.ok_or_else(|| malformed(":25:", line))?;
        let balances_currency = self.balances.first().map(|balance| balance.amount.currency);
        let currency = balances_currency
            .or(self.floor_currency)
            .or_else(|| self.sums.iter().find_map(|sum| sum.total.map(|total| total.currency)));
        let status = if self.interim_report { EntryStatus::Pending } else { EntryStatus::Booked };
        let statement_date = statement_date(&self.balances);
        let entries = match currency {
            Some(currency) => self
                .entries
                .into_iter()
                .map(|pending| entry(pending.field61, pending.field86, currency, status, statement_date))
                .collect(),
            None if self.entries.is_empty() => Vec::new(),
            None => return Err(malformed(":60F:", line)),
        };
        let statement = Statement {
            id: Some(id),
            sequence: self.sequence,
            account,
            currency: balances_currency.or(self.floor_currency),
            balances: self.balances.into_iter().map(balance).collect(),
            entries,
            unreadable: self.unreadable,
            additional_information: (!self.information.is_empty()).then(|| self.information.join("\n")),
            more: MoreStatement {
                created_at: self.created_at,
                summary: sums::summary(&self.sums, currency),
                ..MoreStatement::default()
            },
        };
        sums::check(&self.sums, &statement, recorder);
        if check::balances_add_up(&statement) == Some(false) {
            recorder.report(DiagnosticKind::Inconsistent, line, ":62a:");
        }
        Ok(statement)
    }
}

/// The posting date of the closing balance (`:62F:`, or `:62M:` of a
/// page): the booking day of the statement ([DK 8.2.2] "Posting date of
/// balance").
fn statement_date(balances: &[BalanceValue]) -> Option<crate::types::Date> {
    let closing = [BalanceKind::Closing, BalanceKind::InterimClosing];
    let balance = balances.iter().find(|balance| closing.contains(&balance.kind))?;
    balance.date.flatten().map(|(date, _)| date)
}

fn balance(value: BalanceValue) -> Balance {
    Balance {
        kind: value.kind,
        amount: value.amount,
        date: value.date.flatten().map(|(date, _)| date),
        date_time: None,
        credit_lines: Vec::new(),
    }
}

/// `field` as the bank wrote it, its tag before its lines.
fn written(field: &Field<'_>) -> String {
    format!("{}{}", field.tag, field.joined("\n"))
}

/// `:25:`: "BLZ/German account number or BIC/German account number or
/// IBAN", the account number "where necessary with currency" ([DK 8.2.2]).
fn account(text: &str, line: u32, recorder: &mut Recorder) -> Party {
    let mut party = Party::default();
    let Some((bank, number)) = text.split_once('/') else {
        match Iban::parse(text) {
            Ok(iban) => party.iban = Some(iban),
            Err(_) => {
                recorder.report(DiagnosticKind::InvalidAccount, Some(line), ":25:");
                party.account_number = Some(text.to_owned()).filter(|number| !number.is_empty());
            }
        }
        return party;
    };
    let number = number.trim_end_matches(|character: char| character.is_ascii_uppercase());
    party.account_number = Some(number.to_owned()).filter(|number| !number.is_empty());
    if bank.bytes().all(|byte| byte.is_ascii_digit()) {
        party.bank_code = Some(bank.to_owned());
    } else {
        match Bic::parse(bank) {
            Ok(bic) => party.bic = Some(bic),
            Err(_) => recorder.report(DiagnosticKind::InvalidAccount, Some(line), ":25:"),
        }
    }
    party
}
