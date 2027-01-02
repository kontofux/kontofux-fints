//! How many transactions a status report says it is about: the numbers of
//! `OrgnlGrpInfAndSts` and `OrgnlPmtInfAndSts` (`OrgnlNbOfTxs`,
//! `OrgnlCtrlSum`, `NbOfTxsPerSts`), and whether they agree with each other
//! and with the transactions listed.

use std::collections::{BTreeMap, BTreeSet};

use super::reader::status;
use super::{PaymentInformationStatus, Status};
use crate::diag::{DiagnosticKind, Recorder};
use crate::types::Decimal;
use crate::xml::{Node, report_unknown};

/// The children of `NbOfTxsPerSts`.
const PER_STATUS: &[&str] = &["DtldNbOfTxs", "DtldSts", "DtldCtrlSum"];

/// The numbers of one element of a report.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Numbers {
    /// `OrgnlNbOfTxs`.
    pub transactions: Option<u32>,
    /// `OrgnlCtrlSum`.
    pub control_sum: Option<Decimal>,
    /// `NbOfTxsPerSts`, in document order.
    pub per_status: Vec<(Status, u32)>,
    /// Whether a number could not be read, is repeated or contradicts
    /// another one; each is reported, too.
    pub doubtful: bool,
}

impl Numbers {
    /// Reads the numbers of `node`, an `OrgnlGrpInfAndSts` or
    /// `OrgnlPmtInfAndSts` (`path`).
    pub(super) fn read(node: &Node, path: &str, recorder: &mut Recorder) -> Self {
        let mut doubts = Doubts { recorder, any: false };
        let transactions = doubts.number(node, "OrgnlNbOfTxs", path, count);
        let control_sum = doubts.number(node, "OrgnlCtrlSum", path, sum);
        let path = format!("{path}/NbOfTxsPerSts");
        let mut per_status: Vec<(Status, u32)> = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in node.children("NbOfTxsPerSts") {
            let Some((status, count)) = doubts.per_status(entry, &path) else { continue };
            if !seen.insert(status.code().to_owned()) {
                doubts.report(DiagnosticKind::Inconsistent, entry.line, &path);
            }
            per_status.push((status, count));
        }
        Self { transactions, control_sum, per_status, doubtful: doubts.any }
    }

    /// Reports `path` once if one of `parts` cannot be among the
    /// transactions these numbers describe.
    pub(super) fn compare(&mut self, parts: &[Tally], line: u32, path: &str, recorder: &mut Recorder) {
        if !parts.iter().all(|parts| self.admit(parts)) {
            self.doubtful = true;
            recorder.report(DiagnosticKind::Inconsistent, Some(line), path);
        }
    }

    /// Whether `parts` can be among the transactions these numbers
    /// describe: no status has more of them than stated for it, and those
    /// whose status is not stated fit into what the statuses leave of the
    /// whole number.
    fn admit(&self, parts: &Tally) -> bool {
        let stated = Tally::of(&self.per_status);
        let mut unstated: u64 = 0;
        for (code, part) in &parts.by_code {
            match stated.by_code.get(code) {
                Some(count) if part > count => return false,
                Some(_) => {}
                None => unstated = unstated.saturating_add(*part),
            }
        }
        let Some(whole) = self.transactions.map(u64::from) else { return true };
        whole.checked_sub(stated.all).is_some_and(|rest| unstated <= rest) && parts.all <= whole
    }
}

/// Transactions counted, in all and by the status each has of its own.
#[derive(Debug, Default)]
pub(super) struct Tally {
    by_code: BTreeMap<String, u64>,
    all: u64,
}

impl Tally {
    /// The transactions a list of numbers per status describes.
    fn of(per_status: &[(Status, u32)]) -> Self {
        let mut tally = Self::default();
        for (status, count) in per_status {
            tally.add(Some(status.code()), u64::from(*count));
        }
        tally
    }

    /// The transactions the numbers of `blocks` describe: of each block the
    /// number it states, or else what its statuses add up to.
    pub(super) fn of_blocks(blocks: &[PaymentInformationStatus]) -> Self {
        let mut tally = Self::default();
        for numbers in blocks.iter().map(|block| &block.numbers) {
            let per_status = Self::of(&numbers.per_status);
            for (code, count) in per_status.by_code {
                tally.add(Some(&code), count);
            }
            let rest = numbers.transactions.map(u64::from).and_then(|whole| whole.checked_sub(per_status.all));
            tally.add(None, rest.unwrap_or(0));
        }
        tally
    }

    /// Counts `count` transactions with the status `code`, if they have one
    /// of their own.
    pub(super) fn add(&mut self, code: Option<&str>, count: u64) {
        self.all = self.all.saturating_add(count);
        let Some(code) = code else { return };
        match self.by_code.get_mut(code) {
            Some(sum) => *sum = sum.saturating_add(count),
            None => drop(self.by_code.insert(code.to_owned(), count)),
        }
    }

    /// Adds the transactions of `other`.
    pub(super) fn join(&mut self, other: &Self) {
        let with_status = other.by_code.values().fold(0_u64, |sum, count| sum.saturating_add(*count));
        for (code, count) in &other.by_code {
            self.add(Some(code), *count);
        }
        self.add(None, other.all.saturating_sub(with_status));
    }
}

/// Reads numbers and remembers whether one of them was reported.
struct Doubts<'a> {
    recorder: &'a mut Recorder,
    any: bool,
}

impl Doubts<'_> {
    fn report(&mut self, kind: DiagnosticKind, line: u32, path: &str) {
        self.any = true;
        self.recorder.report(kind, Some(line), path);
    }

    /// The only child `name` of `node`. A repeated one is reported and not
    /// used: nothing says which one counts.
    fn only<'n>(&mut self, node: &'n Node, name: &str, path: &str) -> Option<&'n Node> {
        let first = node.child(name)?;
        if let Some(second) = node.children(name).nth(1) {
            self.report(DiagnosticKind::Inconsistent, second.line, &format!("{path}/{name}"));
            return None;
        }
        Some(first)
    }

    /// The child `name` of `node` as a number; one that is not a number is
    /// reported.
    fn number<T>(&mut self, node: &Node, name: &str, path: &str, parse: fn(&str) -> Option<T>) -> Option<T> {
        let child = self.only(node, name, path)?;
        let number = child.value().and_then(parse);
        if number.is_none() {
            self.report(DiagnosticKind::InvalidNumber, child.line, &format!("{path}/{name}"));
        }
        number
    }

    /// One `NbOfTxsPerSts`. Without a number that can be read there is
    /// none; without a status it has the empty one.
    fn per_status(&mut self, entry: &Node, path: &str) -> Option<(Status, u32)> {
        report_unknown(entry, PER_STATUS, path, self.recorder);
        for name in ["DtldNbOfTxs", "DtldSts"] {
            if entry.children(name).all(|child| child.value().is_none()) {
                self.report(DiagnosticKind::MissingField, entry.line, &format!("{path}/{name}"));
            }
        }
        let code = self.only(entry, "DtldSts", path).and_then(Node::value);
        let status = code.map(|code| status(code, entry.line, &format!("{path}/DtldSts"), self.recorder));
        // Not handed on, but a number that is there is never ignored.
        let _ = self.number(entry, "DtldCtrlSum", path, sum);
        let count = self.number(entry, "DtldNbOfTxs", path, count)?;
        Some((status.unwrap_or_else(|| Status::Other(String::new())), count))
    }
}

/// `Max15NumericText`: 1 to 15 digits; here at most [`u32::MAX`].
fn count(text: &str) -> Option<u32> {
    let digits = text.len() <= 15 && text.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
}

/// `DecimalNumber`, as a sum of amounts not negative.
fn sum(text: &str) -> Option<Decimal> {
    Decimal::parse(text).ok().filter(|sum| !sum.is_negative())
}
