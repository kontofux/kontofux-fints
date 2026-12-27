//! The part of a statement answer a document came in, and what it decides
//! about the status of its entries [Messages C.2.1.1.1, C.2.3.1.1.1].

use crate::camt::{Unstated, UnstatedEntries};
use crate::diag::{Diagnostic, DiagnosticKind, Limits, Location, Read};
use crate::model::{EntryStatus, Statement, check};

/// The part of `HIKAZ` or `HICAZ` a document came in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Slot {
    /// "Gebuchte Umsätze": MT940, or a booked camt document.
    Booked,
    /// "Nicht gebuchte Umsätze": MT942, or a pending camt document.
    Pending,
}

/// The status the slot gives an entry of `status`, where it differs;
/// `unstated` says that the camt entry had none the reader knows, and why.
///
/// The pending slot says "not booked" of everything in it, so that an entry
/// without a usable status is pending. The booked slot says it only of an
/// entry without any: an unknown code there may mean anything but booked.
fn decided(slot: Slot, swift: bool, status: EntryStatus, unstated: Option<Unstated>) -> Option<EntryStatus> {
    match slot {
        Slot::Pending if status == EntryStatus::Booked || unstated.is_some() => Some(EntryStatus::Pending),
        Slot::Booked if swift && status != EntryStatus::Booked => Some(EntryStatus::Booked),
        Slot::Booked if unstated == Some(Unstated::Missing) && status == EntryStatus::Information => {
            Some(EntryStatus::Booked)
        }
        _ => None,
    }
}

/// Applies the slot to every entry of `read`; `unstated` in document order.
pub(super) fn apply(
    read: &mut Read<Vec<Statement>>,
    unstated: &UnstatedEntries,
    slot: Slot,
    swift: bool,
    limits: &Limits,
) {
    let why = |statement: usize, entry: usize| {
        let found = unstated.binary_search_by_key(&(statement, entry), |(position, _)| *position).ok()?;
        unstated.get(found).map(|(_, why)| *why)
    };
    let mut changed = Vec::new();
    for (index, statement) in read.value.iter_mut().enumerate() {
        let before = check::balances_add_up(statement);
        let mut any = false;
        for (position, entry) in statement.entries.iter_mut().enumerate() {
            if let Some(status) = decided(slot, swift, entry.status, why(index, position)) {
                entry.status = status;
                any = true;
            }
        }
        if any {
            changed.push((index, before, check::balances_add_up(statement)));
        }
    }
    for (statement, before, after) in changed {
        rebalanced(read, statement, before, after, limits);
        let location = Location { line: None, field: String::new(), statement: Some(statement), entry: None };
        push(read, Diagnostic { kind: DiagnosticKind::StatusFromSlot, location }, limits);
    }
}

/// The balance check of a statement whose entries changed status, again:
/// the reader judged them by their content (only booked entries add up to
/// the closing balance). A contradiction that the slot resolves is taken
/// back; one that it creates is added.
fn rebalanced(
    read: &mut Read<Vec<Statement>>,
    statement: usize,
    before: Option<bool>,
    after: Option<bool>,
    limits: &Limits,
) {
    let balance = |diagnostic: &Diagnostic| {
        diagnostic.kind == DiagnosticKind::Inconsistent
            && diagnostic.location.statement == Some(statement)
            && diagnostic.location.entry.is_none()
            && (diagnostic.location.field.starts_with(":62") || diagnostic.location.field.ends_with("/Bal"))
    };
    match (before, after) {
        (Some(false), Some(true)) => {
            read.inconsistencies = read.inconsistencies.saturating_sub(1);
            read.diagnostics.retain(|diagnostic| !balance(diagnostic));
        }
        (Some(true), Some(false)) => {
            read.inconsistencies = read.inconsistencies.saturating_add(1);
            let location = Location { line: None, field: ":62a:".to_owned(), statement: Some(statement), entry: None };
            push(read, Diagnostic { kind: DiagnosticKind::Inconsistent, location }, limits);
        }
        _ => {}
    }
}

/// Keeps `diagnostic` within the bound, or counts it.
fn push(read: &mut Read<Vec<Statement>>, diagnostic: Diagnostic, limits: &Limits) {
    if read.diagnostics.len() < limits.max_diagnostics {
        read.diagnostics.push(diagnostic);
    } else {
        read.suppressed = read.suppressed.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slot_decides_where_the_content_contradicts_it() {
        // [Messages C.2.1.1.1] MT940 holds booked, MT942 pending entries;
        // the pending slot is never booked.
        use EntryStatus::{Booked, Future, Information, Pending};
        use Unstated::{Missing, Unknown};
        assert_eq!(decided(Slot::Pending, true, Booked, None), Some(Pending));
        assert_eq!(decided(Slot::Pending, false, Booked, None), Some(Pending));
        assert_eq!(decided(Slot::Booked, true, Pending, None), Some(Booked));
        // An entry without a usable status.
        assert_eq!(decided(Slot::Pending, false, Information, Some(Missing)), Some(Pending));
        assert_eq!(decided(Slot::Pending, false, Information, Some(Unknown)), Some(Pending));
        assert_eq!(decided(Slot::Pending, false, Booked, Some(Missing)), Some(Pending), "of a camt.053");
        assert_eq!(decided(Slot::Booked, false, Information, Some(Missing)), Some(Booked));
        assert_eq!(decided(Slot::Booked, false, Information, Some(Unknown)), None, "not known to be booked");
        // A camt status the reader knows stays.
        assert_eq!(decided(Slot::Booked, false, Pending, None), None);
        for slot in [Slot::Booked, Slot::Pending] {
            assert_eq!(decided(slot, false, Information, None), None);
            assert_eq!(decided(slot, false, Future, None), None);
        }
    }
}
