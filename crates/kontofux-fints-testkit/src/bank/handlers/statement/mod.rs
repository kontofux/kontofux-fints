//! Kontoumsätze/Zeitraum: `HKKAZ` in MT940 [Messages C.2.1.1.1] and
//! `HKCAZ` in camt [Messages C.2.3.1.1.1], cut into the pages of the
//! scenario's [`MockStatement`] with touchdown points [Formals B.6.3];
//! and Vormerkposten, `HKVMK` [Messages C.2.1.1.5], in those of its
//! [`MockPendingItems`](crate::bank::MockPendingItems).
//!
//! Each page but the last ends with 3040 and the touchdown point of the
//! next page; the last with 0020. The pending transactions come with the
//! first page; those of later days only for a request that names such an end
//! ([`MockStatement::pending_through`]). An account without a statement in
//! the requested format is answered with 3010, "Es liegen keine Einträge
//! vor".

mod camt;
mod mt940;
mod pending;

use kontofux_fints::types::{Date, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::element::{Bytes, Num};

use super::Cx;
use super::common::Named;
use crate::bank::account::{MockStatement, StatementFormat};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::Code;

pub(crate) use self::camt::Camt;
pub(crate) use self::mt940::Mt940;
pub(crate) use self::pending::Pending;

/// How the mock bank spells the touchdown point of a page: the page's
/// number after this prefix. Opaque to the client, as any bank's.
const TOUCHDOWN_PREFIX: &str = "TESTKIT-PAGE-";

/// "Speicherzeitraum" in the parameters: how many days back the bank keeps
/// transactions [Messages D].
const RETENTION_DAYS: u64 = 365;

/// The page a request with this touchdown point asks for: page 1 without
/// one, 0 for a touchdown point the mock bank did not issue.
pub(super) fn page_number(touchdown: Option<&Touchdown>) -> u32 {
    match touchdown {
        None => 1,
        Some(touchdown) => touchdown
            .as_str()
            .strip_prefix(TOUCHDOWN_PREFIX)
            .and_then(|number| number.parse().ok())
            .filter(|number| *number > 1)
            .unwrap_or(0),
    }
}

/// The touchdown point of page `page`.
pub(super) fn touchdown_of(page: u32) -> String {
    format!("{TOUCHDOWN_PREFIX}{page}")
}

/// "Speicherzeitraum" as an element.
fn retention_days() -> Result<Num<4>, EncodeError> {
    Num::new(RETENTION_DAYS).map_err(|_| EncodeError::Invalid { field: "retention_days" })
}

/// A document as a binary element.
fn binary(document: &[u8]) -> Result<Bytes, EncodeError> {
    Bytes::new(document.to_vec()).map_err(|_| EncodeError::Invalid { field: "statement" })
}

/// The statement of the named account in a format `wanted` accepts.
fn statement_of<'s>(
    scenario: &'s Scenario,
    named: &Named,
    wanted: impl Fn(&StatementFormat) -> bool,
) -> Option<&'s MockStatement> {
    scenario.statements.iter().find(|statement| named.is(&statement.account) && wanted(&statement.format))
}

/// The bank declines the request: 9050 for the message, `code` for the
/// segment [Formals B.7.5.2].
fn refuse(cx: &mut Cx<'_>, code: u16, text: &str) {
    cx.answer.message(9050, "Die Nachricht enthält Fehler.");
    cx.answer.segment(cx.reference, code, text);
}

/// The page of `statement` that a request with `touchdown` asks for.
struct Page<'s> {
    documents: &'s [Vec<u8>],
    pending: Option<&'s [u8]>,
}

/// The page of `statement` that the request asks for, as [`page_at`]; `until`
/// is the end the request names.
fn page<'s>(
    cx: &mut Cx<'_>,
    statement: Option<&'s MockStatement>,
    touchdown: Option<&Touchdown>,
    until: Option<Date>,
) -> Option<Page<'s>> {
    let pages = statement.map(|statement| statement.pages.as_slice()).unwrap_or_default();
    let (number, documents) = page_at(cx, pages, touchdown)?;
    let pending = statement.filter(|_| number == 1).and_then(|statement| {
        let later = statement.pending_through.as_ref().filter(|(date, _)| until.is_some_and(|until| until >= *date));
        later.map(|(_, document)| document).or(statement.pending.as_ref())
    });
    let pending = pending.map(Vec::as_slice);
    Some(Page { documents, pending })
}

/// Writes the return codes of the page among `pages` that the request asks
/// for and returns it with its number; `None` when there is nothing to
/// deliver (3010) or the touchdown point is unknown (9210), whose codes are
/// written too.
fn page_at<'s, P>(cx: &mut Cx<'_>, pages: &'s [P], touchdown: Option<&Touchdown>) -> Option<(u32, &'s P)> {
    if pages.is_empty() {
        cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
        return None;
    }
    let number = page_number(touchdown);
    let index = usize::try_from(number).ok().and_then(|number| number.checked_sub(1));
    let Some((index, page)) = index.and_then(|index| Some((index, pages.get(index)?))) else {
        refuse(cx, 9210, "Aufsetzpunkt ungültig.");
        return None;
    };
    if index.saturating_add(1) < pages.len() {
        let more = Code::new(3040, "Es liegen weitere Informationen vor.");
        cx.answer.segment_code(cx.reference, more.parameters([touchdown_of(number.saturating_add(1))]));
    } else {
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
    }
    Some((number, page))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touchdown(text: &str) -> Touchdown {
        Touchdown::new(text).unwrap()
    }

    #[test]
    fn the_touchdown_point_names_the_next_page() {
        assert_eq!(page_number(None), 1);
        assert_eq!(page_number(Some(&touchdown(&touchdown_of(2)))), 2);
        assert_eq!(page_number(Some(&touchdown(&touchdown_of(17)))), 17);
    }

    #[test]
    fn a_page_without_its_own_challenge_is_exempted() {
        use crate::bank::transaction::{Sca, Transaction};
        let scenario = Scenario::new().sca_on_page(Transaction::StatementMt940, 2);
        assert_eq!(scenario.sca_of_page(Transaction::StatementMt940, 2), Sca::Required);
        assert_eq!(scenario.sca_of_page(Transaction::StatementMt940, 1), Sca::Exempt);
        assert_eq!(scenario.sca_of_page(Transaction::StatementCamt, 2), Sca::NotRequired);
        assert!(scenario.tan_required(Transaction::StatementMt940), "HIPINS asks for HKTAN with every page");
        assert!(!scenario.tan_required(Transaction::StatementCamt));
    }

    #[test]
    fn a_foreign_touchdown_point_names_no_page() {
        for foreign in ["0054-11-18-13.16.27.302113", "TESTKIT-PAGE-1", "TESTKIT-PAGE-x", "TESTKIT-PAGE-"] {
            assert_eq!(page_number(Some(&touchdown(foreign))), 0, "{foreign}");
        }
    }
}
