//! Sequence A `GENL` of the statements MT 535 and MT 536 [Datenformate
//! C.4, C.5]: page, number, dates, depot and whether anything is in it.

use super::block::Block;
use super::security::account;
use super::values::timestamp;
use super::{Context, Item, malformed};
use crate::diag::{DiagnosticKind, ReadError};
use crate::securities::{Continuation, DepotAccount, Pagination, Timestamp};

/// Which statement sequence A belongs to: they differ in the point in
/// time (MT 535, `:98a::STAT//`) or the period (MT 536, `:69a::STAT//`)
/// they refer to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Statement {
    /// MT 535.
    Holdings,
    /// MT 536.
    Transactions,
}

/// What sequence A says.
#[derive(Debug)]
pub(crate) struct General {
    pub pagination: Option<Pagination>,
    pub number: Option<String>,
    pub prepared: Option<Timestamp>,
    pub as_of: Option<Timestamp>,
    pub period: Option<(Timestamp, Timestamp)>,
    pub depot: DepotAccount,
    /// `:17B::ACTI//`, with the line of the field; `None` where missing.
    pub activity: Option<(bool, u32)>,
}

/// Fields collected before the mandatory ones are checked.
#[derive(Debug, Default)]
struct Fields {
    pagination: Option<Pagination>,
    seen_pagination: bool,
    number: Option<String>,
    prepared: Option<Timestamp>,
    reference: Option<Timestamp>,
    seen_reference: bool,
    period: Option<(Timestamp, Timestamp)>,
    seen_period: bool,
    depot: Option<DepotAccount>,
    activity: Option<(bool, u32)>,
}

/// Reads sequence A of `message` as `statement` has it. Without sequence
/// A or its depot the message has no meaning ([`ReadError::Malformed`]);
/// what else is missing is reported.
pub(crate) fn general(message: &Block<'_>, statement: Statement, cx: &mut Context<'_>) -> Result<General, ReadError> {
    let block = message.first("GENL").ok_or_else(|| malformed(":16R:GENL", message.line))?;
    let mut fields = Fields::default();
    for field in &block.fields {
        fields.take(&Item::of(field), statement, cx);
    }
    for inner in &block.blocks {
        // Sequence A of a statement has no blocks within it.
        cx.unknown_block(inner);
    }
    let depot = fields.depot.ok_or_else(|| malformed(":97A::SAFE", block.line))?;
    if !fields.seen_pagination {
        cx.report(DiagnosticKind::MissingField, block.line, ":28E:");
    }
    match statement {
        Statement::Holdings if !fields.seen_reference => {
            cx.report(DiagnosticKind::MissingField, block.line, ":98a::STAT")
        }
        Statement::Transactions if !fields.seen_period => {
            cx.report(DiagnosticKind::MissingField, block.line, ":69a::STAT")
        }
        _ => {}
    }
    if fields.activity.is_none() {
        cx.report(DiagnosticKind::MissingField, block.line, ":17B::ACTI");
    }
    Ok(General {
        pagination: fields.pagination,
        number: fields.number,
        prepared: fields.prepared,
        as_of: fields.reference,
        period: fields.period,
        depot,
        activity: fields.activity,
    })
}

impl General {
    /// Whether the statement has holdings or transactions: `:17B::ACTI//`,
    /// or, where it is missing, whether it has a sequence B. "„N“, wenn
    /// keine Depotbestände [Umsätze] vorhanden (dann muss Folge B
    /// ausgelassen werden)"; `Y` makes sequence B mandatory: a flag that
    /// contradicts the message is reported and kept.
    pub fn activity(&self, has_sequence_b: bool, cx: &mut Context<'_>) -> bool {
        match self.activity {
            Some((active, line)) => {
                if active != has_sequence_b {
                    cx.report(DiagnosticKind::Structure, line, ":17B::ACTI");
                }
                active
            }
            None => has_sequence_b,
        }
    }
}

impl Fields {
    fn take(&mut self, item: &Item<'_, '_>, statement: Statement, cx: &mut Context<'_>) {
        match (item.tag, item.qualifier, statement) {
            (":28E:", _, _) => {
                self.seen_pagination = true;
                self.pagination = pagination(item.value);
                if self.pagination.is_none() {
                    cx.report_at(DiagnosticKind::Structure, item);
                }
            }
            (":13A:", "STAT", _) => {
                self.number = Some(item.value.trim().to_owned()).filter(|number| !number.is_empty())
            }
            (":98A:" | ":98C:", "PREP", _) => self.prepared = cx.timestamp(item),
            (":98A:" | ":98C:", "STAT", Statement::Holdings) => {
                self.seen_reference = true;
                self.reference = cx.timestamp(item);
            }
            (":69A:" | ":69B:", "STAT", Statement::Transactions) => {
                self.seen_period = true;
                self.period = period(item.value);
                if self.period.is_none() {
                    cx.report_at(DiagnosticKind::InvalidDate, item);
                }
            }
            (":97A:", "SAFE", _) => self.depot = account(item.value),
            (":17B:", "ACTI", _) => match item.value {
                "Y" => self.activity = Some((true, item.line)),
                "N" => self.activity = Some((false, item.line)),
                _ => cx.report_at(DiagnosticKind::UnknownCode, item),
            },
            // Constants: the sender's reference, the function of the
            // message (`:23G:NEWM`, or `:23G::NEWM` as the table of
            // [Datenformate C.5] spells it), the type of statement.
            (":20C:", "SEME", _) | (":23G:", _, _) | (":22F:", "STTY", Statement::Holdings) => {}
            _ => cx.unknown(item),
        }
    }
}

/// `:28E:` page number `n ..5`, `/`, and `ONLY`, `MORE` or `LAST`.
fn pagination(value: &str) -> Option<Pagination> {
    let (page, continuation) = value.split_once('/')?;
    let digits = (1..=5).contains(&page.len()) && page.bytes().all(|byte| byte.is_ascii_digit());
    let page = digits.then(|| page.parse::<u32>().ok()).flatten()?;
    let continuation = match continuation.trim() {
        "ONLY" => Continuation::Only,
        "MORE" => Continuation::More,
        "LAST" => Continuation::Last,
        _ => return None,
    };
    (page > 0).then_some(Pagination { page, continuation })
}

/// `:69A:` (from `/` to, dates) or `:69B:` (dates with times).
fn period(value: &str) -> Option<(Timestamp, Timestamp)> {
    let (from, to) = value.split_once('/')?;
    Some((timestamp(from)?, timestamp(to)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_a_number_and_a_continuation() {
        let page = pagination("2/LAST").unwrap();
        assert_eq!((page.page(), page.continuation()), (2, Continuation::Last));
        for invalid in ["0/ONLY", "1/NEXT", "123456/MORE", "x/ONLY", "1", "/ONLY", "+1/ONLY"] {
            assert_eq!(pagination(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn a_period_has_two_points_in_time() {
        let (from, to) = period("20261101000000/20261130235959").unwrap();
        assert_eq!((from.date().day(), to.time().map(|time| time.second())), (1, Some(59)));
        assert!(period("20261101/20261131").is_none());
        assert!(period("20261101").is_none());
    }
}
