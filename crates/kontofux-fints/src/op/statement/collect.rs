//! Keeping the pages of a statement until the last one arrived.

use super::{Booked, StatementPage};
use crate::limits::{LimitExceeded, LimitKind};
use crate::payload::{CollectError, Collector, Payload, PayloadFormat};

/// Collects the pages of a [`Statement`](super::Statement) under a size
/// limit: MT940 fragments are joined into one document, camt documents are
/// kept one by one; the pending transactions are kept apart from the
/// booked, MT942 fragments joined like MT940 (a bank may cut transparent
/// data anywhere, also inside "Nicht gebuchte Umsätze" [Formals B.6.3]),
/// camt documents one by one.
///
/// The limit counts every byte kept, booked and pending. On error nothing
/// of the refused page was kept.
#[derive(Debug, Clone)]
pub struct StatementCollector {
    max_len: usize,
    len: usize,
    booked: BookedParts,
    pending: Vec<Payload>,
}

/// What was collected of the booked transactions so far.
#[derive(Debug, Clone)]
enum BookedParts {
    Nothing,
    Fragments(Collector),
    Documents(Vec<Payload>),
}

impl StatementCollector {
    /// A collector that keeps at most `max_len` bytes in total.
    pub fn new(max_len: usize) -> Self {
        Self { max_len, len: 0, booked: BookedParts::Nothing, pending: Vec::new() }
    }

    /// Adds the next page.
    ///
    /// # Errors
    ///
    /// [`CollectError::Limit`] when the page would exceed the size limit;
    /// [`CollectError::FormatChanged`] when its booked part is of another
    /// kind or format than the pages before it.
    pub fn push(&mut self, page: StatementPage) -> Result<(), CollectError> {
        let max = u64::try_from(self.max_len).unwrap_or(u64::MAX);
        let limit = || CollectError::Limit(LimitExceeded::new(LimitKind::PayloadLen, max));
        let len = page_len(&page).and_then(|added| self.len.checked_add(added)).filter(|len| *len <= self.max_len);
        let len = len.ok_or_else(limit)?;
        if let Some(booked) = page.booked {
            self.push_booked(booked)?;
        }
        if let Some(pending) = page.pending {
            self.push_pending(pending);
        }
        self.len = len;
        Ok(())
    }

    /// MT942 continues the MT942 of the page before; other documents are
    /// complete.
    fn push_pending(&mut self, pending: Payload) {
        match self.pending.last_mut() {
            Some(last) if *last.format() == PayloadFormat::Mt942 && *pending.format() == PayloadFormat::Mt942 => {
                let mut bytes = std::mem::replace(last, Payload::new(PayloadFormat::Mt942, Vec::new())).into_bytes();
                bytes.extend_from_slice(pending.bytes());
                *last = Payload::new(PayloadFormat::Mt942, bytes);
            }
            _ => self.pending.push(pending),
        }
    }

    fn push_booked(&mut self, booked: Booked) -> Result<(), CollectError> {
        match (&mut self.booked, booked) {
            (BookedParts::Nothing, Booked::Fragment(fragment)) => {
                let mut fragments = Collector::new(self.max_len);
                fragments.push(fragment)?;
                self.booked = BookedParts::Fragments(fragments);
            }
            (BookedParts::Nothing, Booked::Documents(documents)) => {
                self.booked = BookedParts::Documents(documents);
            }
            (BookedParts::Fragments(fragments), Booked::Fragment(fragment)) => fragments.push(fragment)?,
            (BookedParts::Documents(kept), Booked::Documents(documents)) => {
                if documents
                    .iter()
                    .any(|document| kept.first().is_some_and(|first| first.format() != document.format()))
                {
                    return Err(CollectError::FormatChanged);
                }
                kept.extend(documents);
            }
            _ => return Err(CollectError::FormatChanged),
        }
        Ok(())
    }

    /// The documents of the statement: the booked ones (for MT940 the one
    /// joined document, for camt every document in the bank's order) and
    /// the pending ones.
    pub fn finish(self) -> StatementDocuments {
        let booked = match self.booked {
            BookedParts::Nothing => Vec::new(),
            BookedParts::Fragments(fragments) => fragments.finish().into_iter().collect(),
            BookedParts::Documents(documents) => documents,
        };
        StatementDocuments { booked, pending: self.pending }
    }
}

/// The bytes of a page; `None` beyond `usize`.
fn page_len(page: &StatementPage) -> Option<usize> {
    let booked = page.booked.iter().flat_map(|booked| booked.payloads()).map(|payload| payload.bytes().len());
    let pending = page.pending.iter().map(|pending| pending.bytes().len());
    booked.chain(pending).try_fold(0usize, usize::checked_add)
}

/// The documents of a collected statement, each complete and ready for a
/// reader of its format ([`Payload::format`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatementDocuments {
    booked: Vec<Payload>,
    pending: Vec<Payload>,
}

impl StatementDocuments {
    /// The booked transactions: one MT940 document, or the camt documents
    /// in the bank's order. Empty when the bank had no entries.
    pub fn booked(&self) -> &[Payload] {
        &self.booked
    }

    /// The transactions not booked yet (MT942 or camt.052), as the bank
    /// sent them.
    pub fn pending(&self) -> &[Payload] {
        &self.pending
    }

    /// Both lists, without copying.
    pub fn into_parts(self) -> (Vec<Payload>, Vec<Payload>) {
        (self.booked, self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SepaDescriptor;

    fn mt940(text: &str) -> StatementPage {
        StatementPage::new(Some(Booked::Fragment(Payload::new(PayloadFormat::Mt940, text.into()))), None)
    }

    fn camt(texts: &[&str]) -> StatementPage {
        let schema = SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08").unwrap();
        let documents =
            texts.iter().map(|text| Payload::new(PayloadFormat::Sepa(schema.clone()), text.as_bytes().to_vec()));
        StatementPage::new(Some(Booked::Documents(documents.collect())), None)
    }

    fn texts(payloads: &[Payload]) -> Vec<&[u8]> {
        payloads.iter().map(Payload::bytes).collect()
    }

    #[test]
    fn mt940_fragments_become_one_document() {
        let mut collector = StatementCollector::new(64);
        collector.push(mt940(":20:STA")).unwrap();
        collector.push(mt940("RTUMS\r\n")).unwrap();
        assert_eq!(texts(collector.finish().booked()), [b":20:STARTUMS\r\n"]);
    }

    #[test]
    fn camt_documents_stay_apart_across_pages() {
        let mut collector = StatementCollector::new(64);
        collector.push(camt(&["<a/>", "<b/>"])).unwrap();
        collector.push(camt(&["<c/>"])).unwrap();
        assert_eq!(texts(collector.finish().booked()), [b"<a/>", b"<b/>", b"<c/>"]);
    }

    #[test]
    fn pending_documents_are_kept_apart_from_the_booked() {
        let mut collector = StatementCollector::new(64);
        let pending = Payload::new(PayloadFormat::Mt942, b"pending".to_vec());
        collector.push(StatementPage::new(None, Some(pending))).unwrap();
        let documents = collector.finish();
        assert!(documents.booked().is_empty());
        assert_eq!(texts(documents.pending()), [b"pending"]);
    }

    #[test]
    fn mt942_fragments_of_several_pages_become_one_document() {
        // [Formals B.6.3] the bank may cut "Nicht gebuchte Umsätze" too.
        let mut collector = StatementCollector::new(64);
        let pending = |text: &str| Payload::new(PayloadFormat::Mt942, text.as_bytes().to_vec());
        let page = |booked: &str, text: &str| {
            let booked = Booked::Fragment(Payload::new(PayloadFormat::Mt940, booked.as_bytes().to_vec()));
            StatementPage::new(Some(booked), Some(pending(text)))
        };
        collector.push(page(":20:A", ":20:P")).unwrap();
        collector.push(page("B", "Q\r\n")).unwrap();
        assert_eq!(texts(collector.finish().pending()), [b":20:PQ\r\n"]);
    }

    #[test]
    fn the_limit_counts_every_byte_and_a_refused_page_changes_nothing() {
        let mut collector = StatementCollector::new(8);
        collector.push(camt(&["<a/>"])).unwrap();
        let error = collector.push(camt(&["<b/>", "<c/>"])).unwrap_err();
        assert_eq!(error, CollectError::Limit(LimitExceeded::new(LimitKind::PayloadLen, 8)));
        collector.push(camt(&["<d/>"])).unwrap();
        assert_eq!(texts(collector.finish().booked()), [b"<a/>", b"<d/>"]);
    }

    #[test]
    fn fragments_and_documents_do_not_mix() {
        let mut collector = StatementCollector::new(64);
        collector.push(mt940("a")).unwrap();
        assert_eq!(collector.push(camt(&["<b/>"])).unwrap_err(), CollectError::FormatChanged);
    }

    #[test]
    fn nothing_collected_is_no_document() {
        assert_eq!(StatementCollector::new(1).finish(), StatementDocuments::default());
    }
}
