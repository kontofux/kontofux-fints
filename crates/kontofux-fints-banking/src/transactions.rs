//! What [`Bank::transactions`](crate::blocking::Bank::transactions) yields:
//! the statements the bank sent, read into the two-level model of
//! `kontofux-fints-formats`, with a flat view for "one line per
//! transaction", sorted by what each entry says it is.

use kontofux_fints::feedback::FeedbackSet;
use kontofux_fints::op::{Payload, StatementDocuments};
use kontofux_fints_formats::bridge::{self, Slot};
use kontofux_fints_formats::{Diagnostic, Entry, EntryStatus, Format, Limits, Severity, Statement, Transaction};

use crate::error::{Error, Gap};
use crate::pending::PendingList;
use crate::period::Period;

/// The transactions of an account, read from the statements the bank sent.
///
/// Two levels, as the bank books them: an [`Entry`] is what the bank booked
/// as one line (for a batch, the sum, with the bank's reference and booking
/// data), and each entry consists of its transactions' details.
/// [`Transactions::booked`] is the flat view, one item per transaction,
/// each with the entry it was booked in; [`Transactions::booked_entries`]
/// is the upper level. Statements with their balances are
/// [`Transactions::statements`].
///
/// **Booked means booked.** A bank delivers booked and not yet booked
/// transactions in separate documents, but a camt document may hold
/// entries of another status in either. Each entry is sorted by its own
/// status: [`Transactions::booked`] holds the booked entries of all
/// documents, [`Transactions::pending`] the announced ones,
/// [`Transactions::information`] those for information only (camt `INFO`).
/// Where an entry has no status, the document's part of the answer decides:
/// booked or not booked; an unknown one in the part not booked is pending,
/// in the booked part information.
///
/// Pages and documents are joined in the bank's order: the oldest statement
/// first, as the bank delivers them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Transactions {
    pub(crate) booked: Vec<Statement>,
    pub(crate) pending: Vec<Statement>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) suppressed: usize,
    /// The contradictions of all documents, kept or not.
    pub(crate) inconsistencies: usize,
    pub(crate) format: Option<Format>,
    pub(crate) period: Period,
    /// The bank's retention period moved the start the application asked
    /// for.
    pub(crate) shortened: bool,
    pub(crate) pending_list: PendingList,
    /// The bank's own list is among the pending statements. Gaps of theirs
    /// are the list's then ([`Transactions::statement_gaps`]). Those of the
    /// statement's own pending document have none, as the list would not
    /// have been asked for; except for a period in the past, whose pending
    /// document does not count: an entry of it that could not be read is
    /// only in [`Statement::unreadable`] and the diagnostics.
    pub(crate) listed: bool,
    /// What the bank said on its list, where it was asked for.
    pub(crate) pending_feedback: FeedbackSet,
}

impl Transactions {
    /// Reads the collected documents of a statement, each with the reader
    /// its format names (MT940/MT942, or camt under its schema). The
    /// diagnostics of all documents together are bounded by
    /// [`Limits::max_diagnostics`]; the rest are counted
    /// ([`Transactions::suppressed_diagnostics`]).
    ///
    /// # Errors
    ///
    /// [`Error::Statement`] when a document cannot be read: nothing of the
    /// statement is returned then, so that no transaction goes missing
    /// unnoticed.
    pub(crate) fn read(documents: StatementDocuments, limits: &Limits) -> Result<Self, Error> {
        let (booked, pending) = documents.into_parts();
        let mut transactions = Self { format: booked.first().and_then(bridge::format_of), ..Self::default() };
        for document in &booked {
            let statements = transactions.read_document(document, limits, Slot::Booked)?;
            transactions.booked.extend(statements);
        }
        let in_booked = transactions.inconsistencies;
        for document in &pending {
            let statements = transactions.read_document(document, limits, Slot::Pending)?;
            transactions.pending.extend(statements);
        }
        // A field without a document in it says nothing about pending
        // transactions; a document without entries says there are none.
        if !transactions.pending.is_empty() {
            let inconsistencies = transactions.inconsistencies.saturating_sub(in_booked);
            let gaps = gaps_of(transactions.pending.iter(), inconsistencies);
            transactions.pending_list = PendingList::in_statement(gaps);
        } else if transactions.pending_entries().next().is_some() {
            transactions.pending_list = PendingList::in_statement(transactions.gaps());
        }
        Ok(transactions)
    }

    /// Reads the bank's own list of pending transactions, an MT942; `None`
    /// is an empty list.
    ///
    /// # Errors
    ///
    /// As [`Transactions::read`].
    pub(crate) fn read_pending(document: Option<&Payload>, limits: &Limits) -> Result<Self, Error> {
        let mut transactions = Self { listed: true, ..Self::default() };
        if let Some(document) = document {
            transactions.pending = transactions.read_document(document, limits, Slot::Pending)?;
        }
        Ok(transactions)
    }

    /// Whether the bank's own list can add to what the statement says: it
    /// names no pending transaction, and its part for them has no gap that
    /// could hide one.
    pub(crate) fn names_none_pending(&self) -> bool {
        matches!(self.pending_list, PendingList::NotRequested | PendingList::InStatement)
            && self.pending_entries().next().is_none()
    }

    /// Adds the bank's own list to a statement that named no pending
    /// transactions, its diagnostics within `max_diagnostics`. Its
    /// contradictions stay with the list ([`PendingList::Incomplete`]). What
    /// the statement's pending document held besides (entries for
    /// information only) stays.
    pub(crate) fn add_listed(&mut self, listed: Self, max_diagnostics: usize) {
        self.pending.extend(listed.pending);
        self.pending_list = listed.pending_list;
        self.listed = true;
        self.pending_feedback = listed.pending_feedback;
        self.suppressed = self.suppressed.saturating_add(listed.suppressed);
        for diagnostic in listed.diagnostics {
            self.keep(diagnostic, max_diagnostics);
        }
    }

    /// Notes that the bank's own list did not come, because of `error`.
    ///
    /// With `none_stands`, a statement that said there are none keeps its
    /// word, as it would without a list: a bank that does not give the list
    /// answers so every time, and an application must not keep a pending
    /// transaction for ever because of it.
    pub(crate) fn list_failed(&mut self, list: PendingList, none_stands: bool, error: &Error) {
        if !(none_stands && self.pending_list == PendingList::InStatement) {
            self.pending_list = list;
        }
        self.pending_feedback = error.feedback().cloned().unwrap_or_default();
    }

    /// The statements of one document, the slot of the answer deciding the
    /// status of its entries; its diagnostics are kept
    /// within the bound, the rest counted.
    fn read_document(&mut self, document: &Payload, limits: &Limits, slot: Slot) -> Result<Vec<Statement>, Error> {
        let read = bridge::read_statements_in(document, limits, slot)?;
        self.suppressed = self.suppressed.saturating_add(read.suppressed);
        self.inconsistencies = self.inconsistencies.saturating_add(read.inconsistencies);
        for diagnostic in read.diagnostics {
            self.keep(diagnostic, limits.max_diagnostics);
        }
        Ok(read.value)
    }

    /// Keeps `diagnostic` within `max`; beyond it, one about a value or an
    /// item displaces the last kept notice, as each
    /// reader does.
    fn keep(&mut self, diagnostic: Diagnostic, max: usize) {
        if self.diagnostics.len() < max {
            self.diagnostics.push(diagnostic);
            return;
        }
        self.suppressed = self.suppressed.saturating_add(1);
        let notice = |kept: &Diagnostic| kept.kind.severity() == Severity::Notice;
        if diagnostic.kind.severity() > Severity::Notice {
            if let Some(index) = self.diagnostics.iter().rposition(notice) {
                self.diagnostics.remove(index);
                self.diagnostics.push(diagnostic);
            }
        }
    }

    /// What the statements lack: the entries the readers could not read,
    /// and contradictions that say an entry may be missing or misread.
    pub(crate) fn gaps(&self) -> Vec<Gap> {
        gaps_of(self.all_statements(), self.inconsistencies)
    }

    /// As [`Transactions::gaps`], without those of the bank's own list of
    /// pending transactions, which [`PendingList::Incomplete`] names.
    pub(crate) fn statement_gaps(&self) -> Vec<Gap> {
        match self.listed {
            true => gaps_of(self.booked.iter(), self.inconsistencies),
            false => self.gaps(),
        }
    }

    fn all_statements(&self) -> impl Iterator<Item = &Statement> {
        self.booked.iter().chain(&self.pending)
    }

    /// The transactions of `status`, one item per transaction.
    fn with_status(&self, status: EntryStatus) -> impl Iterator<Item = Transaction<'_>> {
        self.all_statements().flat_map(Statement::transactions).filter(move |line| line.entry().status() == status)
    }

    /// The entries of `status`.
    fn entries_with_status(&self, status: EntryStatus) -> impl Iterator<Item = &Entry> {
        self.all_statements().flat_map(|statement| statement.entries()).filter(move |entry| entry.status() == status)
    }

    /// The booked transactions, one item per transaction, over all
    /// statements in order: a batch the bank itemised gives one item per
    /// transaction in it, with the batch's entry at hand
    /// ([`Transaction::entry`]). Only entries with the status
    /// [`EntryStatus::Booked`].
    pub fn booked(&self) -> impl Iterator<Item = Transaction<'_>> {
        self.with_status(EntryStatus::Booked)
    }

    /// The booked entries: what the bank booked as one line each.
    pub fn booked_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries_with_status(EntryStatus::Booked)
    }

    /// The transactions the bank announces but has not booked yet (MT942,
    /// camt entries with status `PDNG`, and those of the pending document
    /// without a status the reader knows), one item per transaction.
    pub fn pending(&self) -> impl Iterator<Item = Transaction<'_>> {
        self.with_status(EntryStatus::Pending)
    }

    /// The entries the bank has not booked yet.
    pub fn pending_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries_with_status(EntryStatus::Pending)
    }

    /// The transactions the bank lists for information only (camt `INFO`):
    /// neither booked nor announced.
    pub fn information(&self) -> impl Iterator<Item = Transaction<'_>> {
        self.with_status(EntryStatus::Information)
    }

    /// The transactions the bank has on its books for a future date (camt
    /// `FUTR`, a code German banks do not use): neither booked nor
    /// announced as pending.
    pub fn future(&self) -> impl Iterator<Item = Transaction<'_>> {
        self.with_status(EntryStatus::Future)
    }

    /// The statements of the booked-transactions documents, with their
    /// balances and numbers.
    pub fn statements(&self) -> &[Statement] {
        &self.booked
    }

    /// The statements of the documents of transactions not booked yet.
    pub fn pending_statements(&self) -> &[Statement] {
        &self.pending
    }

    /// Whether [`Transactions::pending`] is all the bank says is pending
    /// now: **only then may an application that keeps pending transactions
    /// remove one that is no longer named.**
    ///
    /// They came with the statement or from the bank's own list, without a
    /// gap ([`PendingList::InStatement`], [`PendingList::Listed`]), and the
    /// period asked for reaches today. Never for a period that ended in the
    /// past: a statement names none for it, and what was booked since is not
    /// in it, so that a pending transaction would vanish without its
    /// booking. Nor for one whose end was named ([`Period::through`]): what
    /// is dated later is not in it.
    pub fn pending_is_complete(&self) -> bool {
        // An end is kept only where it lies in the past or is named
        // (`Period::within`).
        matches!(self.pending_list, PendingList::InStatement | PendingList::Listed) && self.period.to().is_none()
    }

    /// Where the pending transactions come from, or why they are not all
    /// the bank has. Whether one that is no longer named is gone says
    /// [`Transactions::pending_is_complete`].
    pub fn pending_list(&self) -> &PendingList {
        &self.pending_list
    }

    /// The bank's return codes on its own list of pending transactions, of
    /// all its pages or of its refusal; empty where it was not asked. They
    /// are not among those of the reply, which are about the statement.
    pub fn pending_feedback(&self) -> &FeedbackSet {
        &self.pending_feedback
    }

    /// What the readers noticed and tolerated in the bank's documents, at
    /// most [`Limits::max_diagnostics`].
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// How many further diagnostics the readers noticed and did not keep.
    /// Entries that could not be read are never among these: they make the
    /// result incomplete ([`Error::Incomplete`]).
    pub fn suppressed_diagnostics(&self) -> usize {
        self.suppressed
    }

    /// The format the bank delivered the booked transactions in (MT940, or
    /// camt under its schema); `None` when it delivered none.
    pub fn format(&self) -> Option<Format> {
        self.format
    }

    /// The period asked of the bank: the application's, kept within the
    /// bank's retention period and left open at the end where it reached
    /// today ([`Period::within`]), unless it was named
    /// ([`Period::through`]). Its start is the first day the
    /// transactions are complete for.
    pub fn period(&self) -> Period {
        self.period
    }

    /// Whether the bank's retention period ("Speicherzeitraum") moved the
    /// start the application asked for to a later day: the transactions
    /// before [`Transactions::period`]'s start were not asked for, because
    /// the bank no longer keeps them. Show the shortened period instead of
    /// presenting the history as the one asked for. An
    /// open start ([`Period::all`]) asks for what the bank keeps and is
    /// never shortened.
    pub fn shortened(&self) -> bool {
        self.shortened
    }
}

/// The gaps of `statements` with this many contradictions.
fn gaps_of<'a>(statements: impl Iterator<Item = &'a Statement>, inconsistencies: usize) -> Vec<Gap> {
    let count: usize = statements.map(|statement| statement.unreadable().len()).sum();
    let mut gaps = Vec::new();
    if count > 0 {
        gaps.push(Gap::UnreadableEntries { count });
    }
    if inconsistencies > 0 {
        gaps.push(Gap::Inconsistent { count: inconsistencies });
    }
    gaps
}

#[cfg(test)]
mod tests {
    use kontofux_fints::op::{Booked, PayloadFormat, StatementCollector, StatementPage};

    use super::*;

    const BOOKED: &[u8] = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
        :61:2611171117D0,50NTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";
    const PENDING: &[u8] = b":20:STARTDISPE\r\n:25:12345678/1\r\n:28C:1\r\n:34F:EURD0,00\r\n\
        :13D:2611181000+0100\r\n:61:2611181118D2,00NTRFNONREF\r\n:90D:1EUR2,00\r\n-";

    fn documents(booked: &[u8], pending: Option<&[u8]>) -> StatementDocuments {
        let booked = Booked::Fragment(Payload::new(PayloadFormat::Mt940, booked.to_vec()));
        let pending = pending.map(|bytes| Payload::new(PayloadFormat::Mt942, bytes.to_vec()));
        let mut collector = StatementCollector::new(1 << 16);
        collector.push(StatementPage::new(Some(booked), pending)).unwrap();
        collector.finish()
    }

    #[test]
    fn booked_and_pending_documents_are_read_apart() {
        let transactions = Transactions::read(documents(BOOKED, Some(PENDING)), &Limits::default()).unwrap();

        assert_eq!(transactions.format(), Some(Format::Mt940));
        assert_eq!(transactions.statements().len(), 1);
        let cents = |line: Transaction<'_>| line.amount().and_then(|m| m.value.to_minor_units(2));
        assert_eq!(transactions.booked().map(cents).collect::<Vec<_>>(), [Some(-50)]);
        assert_eq!(transactions.pending().map(cents).collect::<Vec<_>>(), [Some(-200)]);
        assert!(transactions.gaps().is_empty());
    }

    #[test]
    fn a_gap_in_the_booked_document_leaves_the_pending_one_complete() {
        // The closing balance of BOOKED is 0.50.
        let disagrees = [&BOOKED[..BOOKED.len() - 10], b"EUR0,40\r\n-"].concat();
        let transactions = Transactions::read(documents(&disagrees, Some(PENDING)), &Limits::default()).unwrap();
        assert_eq!(transactions.gaps(), [Gap::Inconsistent { count: 1 }]);
        assert_eq!(transactions.pending_list(), &PendingList::InStatement);

        // The sum of the pending debits says 3.00, the entry 2.00.
        let sum = String::from_utf8(PENDING.to_vec()).unwrap().replace(":90D:1EUR2,00", ":90D:1EUR3,00");
        let transactions = Transactions::read(documents(BOOKED, Some(sum.as_bytes())), &Limits::default()).unwrap();
        let gaps = vec![Gap::Inconsistent { count: 1 }];
        assert_eq!(transactions.pending_list(), &PendingList::Incomplete { gaps });
    }

    #[test]
    fn a_document_that_cannot_be_read_fails_the_whole_statement() {
        let error = Transactions::read(documents(b"<html>Wartung</html>", None), &Limits::default()).unwrap_err();
        assert!(matches!(error, Error::Statement(_)), "{error:?}");
    }

    #[test]
    fn an_unreadable_entry_is_a_gap() {
        // The amount of the second `:61:` is no number.
        let gap = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
            :61:2611171117D0,50NTRFNONREF\r\n:61:2611171117DX,YZNTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";
        let transactions = Transactions::read(documents(gap, None), &Limits::default()).unwrap();
        assert_eq!(transactions.gaps(), [Gap::UnreadableEntries { count: 1 }]);
    }

    #[test]
    fn diagnostics_beyond_the_bound_are_counted() {
        let mut limits = Limits::default();
        limits.max_diagnostics = 0;
        // A field MT940 does not know is skipped and noted.
        let lenient = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n:99:X\r\n\
            :62F:C261117EUR1,00\r\n-";
        let bounded = Transactions::read(documents(lenient, None), &limits).unwrap();
        assert!(bounded.diagnostics().is_empty());
        assert!(bounded.suppressed_diagnostics() > 0, "the dropped diagnostic is counted");
    }
}
