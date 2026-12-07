//! A consistency check every statement allows, whatever its format.

use super::{BalanceKind, EntryStatus, Statement};

/// Whether the opening balance plus the booked entries is the closing
/// balance (of the statement, or of its page). `None` where that cannot be
/// checked: a balance missing, balances in different currencies, an entry
/// that could not be read, or a sum beyond the range of the amounts.
pub(crate) fn balances_add_up(statement: &Statement) -> Option<bool> {
    let find = |kinds: [BalanceKind; 2]| statement.balances.iter().find(|balance| kinds.contains(&balance.kind));
    let opening = find([BalanceKind::Opening, BalanceKind::InterimOpening])?;
    let closing = find([BalanceKind::Closing, BalanceKind::InterimClosing])?;
    let currency = opening.amount.currency;
    if closing.amount.currency != currency || !statement.is_complete() {
        return None;
    }
    let mut booked = statement.entries.iter().filter(|entry| entry.status == EntryStatus::Booked);
    let total = booked.try_fold(opening.amount.value, |total, entry| {
        (entry.amount.currency == currency).then(|| total.checked_add(entry.amount.value)).flatten()
    })?;
    Some(total == closing.amount.value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Balance, Entry, Party, TransactionCode};
    use crate::types::{Amount, Currency, Decimal};

    fn money(cents: i64) -> Amount {
        Amount { value: Decimal::new(cents, 2).unwrap(), currency: Currency::EUR }
    }

    fn statement(opening: i64, entries: &[(i64, EntryStatus)], closing: i64) -> Statement {
        let balance = |kind, cents| Balance { kind, amount: money(cents), date: None };
        let entry = |&(cents, status): &(i64, EntryStatus)| Entry {
            status,
            booking_date: None,
            value_date: None,
            amount: money(cents),
            reversal: false,
            reference: None,
            bank_reference: None,
            code: TransactionCode::default(),
            batch: None,
            statement_date: None,
            transactions: Vec::new(),
        };
        Statement {
            id: None,
            sequence: None,
            account: Party::default(),
            currency: Some(Currency::EUR),
            balances: vec![balance(BalanceKind::Opening, opening), balance(BalanceKind::Closing, closing)],
            entries: entries.iter().map(entry).collect(),
            unreadable: Vec::new(),
            additional_information: None,
        }
    }

    #[test]
    fn the_booked_entries_lead_from_the_opening_to_the_closing_balance() {
        let entries = [(-2_500, EntryStatus::Booked), (1_000, EntryStatus::Booked), (-99, EntryStatus::Pending)];
        assert_eq!(balances_add_up(&statement(10_000, &entries, 8_500)), Some(true));
        assert_eq!(balances_add_up(&statement(10_000, &entries, 8_501)), Some(false));
    }

    #[test]
    fn without_both_balances_nothing_is_checked() {
        let mut statement = statement(0, &[], 0);
        statement.balances.truncate(1);
        assert_eq!(balances_add_up(&statement), None);
    }
}
