//! Collecting the diagnostics of one read.

use super::{Diagnostic, DiagnosticKind, Limits, Location, Read, Severity, Unreadable};

/// Collects the diagnostics of one read, bounded by
/// [`Limits::max_diagnostics`]: the first ones are kept, the rest counted.
/// Every diagnostic is located in the statement and entry the reader is at
/// ([`Recorder::at_statement`], [`Recorder::at_entry`]).
#[derive(Debug)]
pub(crate) struct Recorder {
    max_text_len: usize,
    kept: Vec<Diagnostic>,
    max: usize,
    suppressed: usize,
    inconsistencies: usize,
    statement: Option<usize>,
    entry: Option<usize>,
}

impl Recorder {
    /// A recorder for a read bounded by `limits`.
    pub(crate) fn new(limits: &Limits) -> Self {
        Self {
            max_text_len: limits.max_text_len,
            kept: Vec::new(),
            max: limits.max_diagnostics,
            suppressed: 0,
            inconsistencies: 0,
            statement: None,
            entry: None,
        }
    }

    /// The longest single text value ([`Limits::max_text_len`]), which also
    /// bounds what is kept of an item that cannot be read
    /// ([`Unreadable::content`]).
    pub(crate) fn max_text_len(&self) -> usize {
        self.max_text_len
    }

    /// From now on, findings belong to the statement `index` (counted from
    /// zero), outside any entry.
    pub(crate) fn at_statement(&mut self, index: usize) {
        self.statement = Some(index);
        self.entry = None;
    }

    /// From now on, findings belong to the entry `index` of the current
    /// statement; `None`: to the statement itself.
    pub(crate) fn at_entry(&mut self, index: Option<usize>) {
        self.entry = index;
    }

    /// Where `field` (and `line`, where known) is, in the current statement
    /// and entry.
    pub(crate) fn location(&self, line: Option<u32>, field: impl Into<String>) -> Location {
        Location { line, field: field.into(), statement: self.statement, entry: self.entry }
    }

    /// Records that `kind` was noticed at `field` (and `line`, where known).
    pub(crate) fn report(&mut self, kind: DiagnosticKind, line: Option<u32>, field: impl Into<String>) {
        let location = self.location(line, field);
        self.push(Diagnostic { kind, location });
    }

    /// Records an item that could not be read for `reason`, and returns the
    /// record its value keeps.
    pub(crate) fn unreadable(
        &mut self,
        reason: DiagnosticKind,
        line: Option<u32>,
        field: impl Into<String>,
    ) -> Unreadable {
        let location = self.location(line, field);
        self.push(Diagnostic { kind: DiagnosticKind::Unreadable, location: location.clone() });
        Unreadable::new(reason, location)
    }

    /// Keeps `diagnostic` within the bound; beyond it, one about a value or
    /// an item displaces the last kept notice, so that a contradiction is
    /// never crowded out by charset notices.
    fn push(&mut self, diagnostic: Diagnostic) {
        if diagnostic.kind == DiagnosticKind::Inconsistent {
            self.inconsistencies = self.inconsistencies.saturating_add(1);
        }
        if self.kept.len() < self.max {
            self.kept.push(diagnostic);
            return;
        }
        self.suppressed = self.suppressed.saturating_add(1);
        let notice = |kept: &Diagnostic| kept.kind.severity() == Severity::Notice;
        if diagnostic.kind.severity() > Severity::Notice {
            if let Some(index) = self.kept.iter().rposition(notice) {
                self.kept.remove(index);
                self.kept.push(diagnostic);
            }
        }
    }

    /// The result of the read: `value` with what was recorded.
    pub(crate) fn finish<T>(self, value: T) -> Read<T> {
        Read { value, diagnostics: self.kept, suppressed: self.suppressed, inconsistencies: self.inconsistencies }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds<T>(read: &Read<T>) -> Vec<DiagnosticKind> {
        read.diagnostics.iter().map(|diagnostic| diagnostic.kind).collect()
    }

    #[test]
    fn diagnostics_beyond_the_bound_are_counted_and_the_kept_ones_stay_as_they_are() {
        let limits = Limits { max_diagnostics: 2, ..Limits::default() };
        let mut recorder = Recorder::new(&limits);
        recorder.report(DiagnosticKind::UnknownField, Some(1), ":NS:");
        recorder.report(DiagnosticKind::InvalidDate, Some(2), ":61:");
        recorder.report(DiagnosticKind::Charset, Some(3), ":86:");
        recorder.report(DiagnosticKind::Structure, Some(4), ":61:");
        let read = recorder.finish(());
        assert_eq!(kinds(&read), [DiagnosticKind::UnknownField, DiagnosticKind::InvalidDate]);
        assert_eq!(read.diagnostics[1].location.line, Some(2));
        assert_eq!(read.suppressed, 2);
    }

    #[test]
    fn beyond_the_bound_a_contradiction_displaces_a_notice_and_is_counted() {
        // Charset notices of many purposes must not crowd
        // out the one finding that says an entry may be missing.
        let limits = Limits { max_diagnostics: 2, ..Limits::default() };
        let mut recorder = Recorder::new(&limits);
        recorder.report(DiagnosticKind::Charset, Some(1), ":86:");
        recorder.report(DiagnosticKind::Charset, Some(2), ":86:");
        recorder.report(DiagnosticKind::Inconsistent, Some(3), ":62F:");
        let read = recorder.finish(());
        assert_eq!(kinds(&read), [DiagnosticKind::Charset, DiagnosticKind::Inconsistent]);
        assert_eq!((read.suppressed, read.inconsistencies), (1, 1));
    }

    #[test]
    fn a_read_with_only_suppressed_diagnostics_is_not_clean() {
        let mut recorder = Recorder::new(&Limits { max_diagnostics: 0, ..Limits::default() });
        recorder.report(DiagnosticKind::UnknownField, None, "x");
        let read = recorder.finish(());
        assert!(read.diagnostics.is_empty() && read.suppressed == 1 && !read.is_clean());
    }

    #[test]
    fn findings_are_located_in_their_statement_and_entry() {
        let mut recorder = Recorder::new(&Limits::default());
        recorder.at_statement(2);
        recorder.at_entry(Some(5));
        let unreadable = recorder.unreadable(DiagnosticKind::InvalidAmount, Some(40), ":61:");
        recorder.at_statement(3);
        recorder.report(DiagnosticKind::Structure, None, "-");
        assert_eq!(
            (unreadable.reason, unreadable.location.statement, unreadable.location.entry),
            (DiagnosticKind::InvalidAmount, Some(2), Some(5))
        );
        let read = recorder.finish(());
        assert_eq!(kinds(&read), [DiagnosticKind::Unreadable, DiagnosticKind::Structure]);
        assert_eq!(read.diagnostics[0].location, unreadable.location);
        assert_eq!((read.diagnostics[1].location.statement, read.diagnostics[1].location.entry), (Some(3), None));
    }
}
