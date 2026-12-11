//! The number and sum of the debit and the credit entries an MT942 states
//! (`:90D:`, `:90C:`, [DK 8.3.2]), checked against its entries.

use super::values;
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{Statement, Summary, Totals as StatedTotals};
use crate::swift::lexer::Field;
use crate::types::{Amount, Currency, Decimal};

/// What `:90D:` or `:90C:` states.
#[derive(Debug)]
pub(super) struct Sum<'a> {
    field: &'a Field<'a>,
    debit: bool,
    count: Option<usize>,
    pub(super) total: Option<Amount>,
}

/// `:90D:` or `:90C:`: number of entries, currency and total.
pub(super) fn sum<'a>(field: &'a Field<'a>) -> Sum<'a> {
    let text = field.first().trim();
    let digits = text.find(|character: char| !character.is_ascii_digit()).unwrap_or(text.len());
    let (count, total) = text.split_at(digits);
    Sum { field, debit: field.tag == ":90D:", count: count.parse().ok(), total: values::money(total) }
}

/// The stated sums as the statement gives them; a sum in another currency
/// than `currency`, the statement's, is left out of them.
pub(super) fn summary(sums: &[Sum<'_>], currency: Option<Currency>) -> Option<Summary> {
    let totals = |debit: bool| {
        let sum = sums.iter().find(|sum| sum.debit == debit)?;
        let total = sum.total.filter(|total| Some(total.currency) == currency);
        let count = sum.count.and_then(|count| u64::try_from(count).ok());
        Some(StatedTotals { count, sum: total.map(|total| total.value) })
    };
    let summary = Summary { credits: totals(false), debits: totals(true), ..Summary::default() };
    (summary != Summary::default()).then_some(summary)
}

/// Reports every stated sum that does not match the entries of
/// `statement` as [`DiagnosticKind::Inconsistent`].
pub(super) fn check(sums: &[Sum<'_>], statement: &Statement, recorder: &mut Recorder) {
    if sums.is_empty() {
        return;
    }
    let (debits, credits) = (Totals::of(statement, true), Totals::of(statement, false));
    for sum in sums {
        let totals = if sum.debit { &debits } else { &credits };
        if sum.count != Some(totals.count) || sum.total.map(|money| money.value) != totals.total {
            recorder.report(DiagnosticKind::Inconsistent, Some(sum.field.line), sum.field.tag);
        }
    }
}

/// The number and the sum of the debit or the credit entries of a
/// statement.
#[derive(Debug)]
struct Totals {
    count: usize,
    /// `None` on overflow.
    total: Option<Decimal>,
}

impl Totals {
    fn of(statement: &Statement, debit: bool) -> Self {
        let amounts =
            statement.entries.iter().map(|entry| entry.amount.value).filter(|value| value.is_negative() == debit);
        let (count, total) = amounts.fold((0usize, Some(Decimal::ZERO)), |(count, total), value| {
            (count.saturating_add(1), total.and_then(|total| total.checked_add(value.abs())))
        });
        Self { count, total }
    }
}
