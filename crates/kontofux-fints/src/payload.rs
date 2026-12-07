//! Transparent data: documents in formats FinTS carries but does not define.
//!
//! Statements arrive as MT940/MT942 or camt.052, transfers are submitted as
//! pain.001, Verification of Payee reports may arrive as pain.002. To the
//! protocol these are handled like binary data and follow the rules of their
//! own standards (Formals B.3.4). This crate mirrors that: it moves the
//! bytes and never interprets them. Producing and parsing the formats is the
//! job of a companion crate (docs/ARCHITECTURE.md §9.3).

use std::fmt;

use crate::limits::{LimitExceeded, LimitKind};
use crate::types::{Amount, Date, SepaDescriptor};

/// The format of a [`Payload`], as far as the protocol tells.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PayloadFormat {
    /// SWIFT MT940 (booked transactions).
    Mt940,
    /// SWIFT MT942 (pending transactions).
    Mt942,
    /// An ISO 20022 document of the named schema (camt, pain).
    Sepa(SepaDescriptor),
    /// A PDF document (electronic statements).
    Pdf,
    /// SWIFT MT 535, statement of holdings (securities).
    Mt535,
    /// SWIFT MT 536, statement of transactions (securities).
    Mt536,
    /// SWIFT MT 502, securities order (or its copy).
    Mt502,
    /// SWIFT MT 513, execution notice of a securities order.
    Mt513,
    /// SWIFT MT 515, settlement of a securities order.
    Mt515,
    /// A format this version of the library has no name for.
    Other,
}

/// A document received from the bank: opaque bytes plus their format.
///
/// The bytes are untrusted input for whatever parses them. Their content is
/// personal data, so `Debug` prints only format and length.
#[derive(Clone, PartialEq, Eq)]
pub struct Payload {
    format: PayloadFormat,
    bytes: Vec<u8>,
}

impl Payload {
    /// Wraps bytes of a known format.
    pub fn new(format: PayloadFormat, bytes: Vec<u8>) -> Self {
        Self { format, bytes }
    }

    /// The format.
    pub fn format(&self) -> &PayloadFormat {
        &self.format
    }

    /// The document.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The document, without copying.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

impl fmt::Debug for Payload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Payload").field("format", &self.format).field("len", &self.bytes.len()).finish()
    }
}

/// Why a fragment could not be added to a [`Collector`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CollectError {
    /// The collected document would exceed the size the application allowed.
    Limit(LimitExceeded),
    /// The fragment's format differs from that of the fragments before it.
    FormatChanged,
}

impl fmt::Display for CollectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(limit) => limit.fmt(f),
            Self::FormatChanged => f.write_str("payload fragments have different formats"),
        }
    }
}

impl std::error::Error for CollectError {}

/// Joins the fragments of a paged response under a size limit.
///
/// A bank may cut transparent data anywhere, even inside a record (Formals
/// B.6.3), so fragments must be concatenated in the order received before
/// anything parses them.
#[derive(Debug, Clone)]
pub struct Collector {
    max_len: usize,
    payload: Option<Payload>,
}

impl Collector {
    /// A collector that accepts at most `max_len` bytes in total.
    pub fn new(max_len: usize) -> Self {
        Self { max_len, payload: None }
    }

    /// Appends the next fragment. On error nothing was added.
    ///
    /// # Errors
    ///
    /// [`CollectError`] if the fragment does not continue the document (another format, a gap) or
    /// the document would grow beyond its bound; the fragments collected so far stay.
    pub fn push(&mut self, fragment: Payload) -> Result<(), CollectError> {
        let current = self.payload.as_ref().map_or(0, |payload| payload.bytes.len());
        if fragment.bytes.len() > self.max_len.saturating_sub(current) {
            let max = u64::try_from(self.max_len).unwrap_or(u64::MAX);
            return Err(CollectError::Limit(LimitExceeded::new(LimitKind::PayloadLen, max)));
        }
        match &mut self.payload {
            None => self.payload = Some(fragment),
            Some(payload) if payload.format == fragment.format => payload.bytes.extend_from_slice(&fragment.bytes),
            Some(_) => return Err(CollectError::FormatChanged),
        }
        Ok(())
    }

    /// The joined document, or `None` if no fragment was added.
    pub fn finish(self) -> Option<Payload> {
        self.payload
    }
}

/// The SEPA direct debit scheme of an order: which business transaction
/// submits, lists, changes and cancels it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum DebitScheme {
    /// SEPA core direct debit ("SEPA-Basislastschrift", local instrument
    /// `CORE`): `HKDSE`, `HKDME`, `HKDBS`, `HKDMB`, `HKDSA`, `HKDSL`,
    /// `HKDML` [Messages C.10.2.5, C.10.3.2].
    #[default]
    Core,
    /// SEPA business-to-business direct debit ("SEPA-Firmenlastschrift",
    /// local instrument `B2B`): `HKBSE`, `HKBME`, `HKBBS`, `HKBMB`, `HKBSA`,
    /// `HKBSL`, `HKBML` [Messages C.10.2.6, C.10.3.3].
    B2b,
}

/// When a credit transfer document asks to be executed, as its writer
/// wrote it (pain.001 `ReqdExctnDt`; `1999-01-01` is "as soon as possible"
/// [Messages C.10.2.1]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedExecution {
    /// At once: the form of `HKCCS`, `HKIPZ` and standing orders.
    AsSoonAsPossible,
    /// On this day: the form of a scheduled transfer (`HKCSE`).
    On(Date),
}

/// A SEPA document to submit (pain.001, pain.008): the XML and the schema it
/// follows. The library checks the descriptor against the schemas the bank
/// accepts before sending and transmits the XML unchanged. It does not read
/// the XML: what an order checks besides the schema it takes from the facts
/// the document's writer attached (sum, number of transactions, direct debit
/// scheme, requested execution), where they are given.
///
/// Payment data: `Debug` prints only descriptor and length.
#[derive(Clone, PartialEq, Eq)]
pub struct SepaDocument {
    descriptor: SepaDescriptor,
    xml: Vec<u8>,
    control_sum: Option<Amount>,
    transactions: Option<u32>,
    debit_scheme: Option<DebitScheme>,
    execution: Option<RequestedExecution>,
}

impl SepaDocument {
    /// Wraps a finished document.
    pub fn new(descriptor: SepaDescriptor, xml: Vec<u8>) -> Self {
        Self { descriptor, xml, control_sum: None, transactions: None, debit_scheme: None, execution: None }
    }

    /// The same document with the sum of its amounts, as its writer
    /// computed it (the group header's `CtrlSum`). A batch order checks the
    /// total it states against it, and states it where the bank requires a
    /// total and none was given (`kontofux_fints_formats::bridge` sets it).
    #[must_use]
    pub fn with_control_sum(mut self, sum: Amount) -> Self {
        self.control_sum = Some(sum);
        self
    }

    /// The sum of the document's amounts, if its writer said it.
    pub fn control_sum(&self) -> Option<Amount> {
        self.control_sum
    }

    /// The same document with the number of its transactions, as its writer
    /// counted them (the group header's `NbOfTxs`). A single transfer or
    /// direct debit refuses a document of more than one
    /// (`kontofux_fints_formats::bridge` sets it).
    #[must_use]
    pub fn with_transactions(mut self, count: u32) -> Self {
        self.transactions = Some(count);
        self
    }

    /// The number of the document's transactions, if its writer said it.
    pub fn transactions(&self) -> Option<u32> {
        self.transactions
    }

    /// The same pain.008 document with the scheme its local instrument
    /// names (`PmtTpInf/LclInstrm/Cd`: `CORE` or `B2B`), as its writer wrote
    /// it. A direct debit refuses a document of the other scheme
    /// (`kontofux_fints_formats::bridge` sets it).
    #[must_use]
    pub fn with_debit_scheme(mut self, scheme: DebitScheme) -> Self {
        self.debit_scheme = Some(scheme);
        self
    }

    /// The direct debit scheme of a pain.008 document, if its writer said
    /// it.
    pub fn debit_scheme(&self) -> Option<DebitScheme> {
        self.debit_scheme
    }

    /// The same pain.001 document with the execution it requests, as its
    /// writer wrote it. A transfer that executes at once refuses a dated
    /// document, a scheduled transfer an undated one
    /// (`kontofux_fints_formats::bridge` sets it).
    #[must_use]
    pub fn with_requested_execution(mut self, execution: RequestedExecution) -> Self {
        self.execution = Some(execution);
        self
    }

    /// The execution a pain.001 document requests, if its writer said it.
    pub fn requested_execution(&self) -> Option<RequestedExecution> {
        self.execution
    }

    /// The schema the document follows.
    pub fn descriptor(&self) -> &SepaDescriptor {
        &self.descriptor
    }

    /// The document.
    pub fn xml(&self) -> &[u8] {
        &self.xml
    }
}

impl fmt::Debug for SepaDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SepaDocument").field("descriptor", &self.descriptor).field("len", &self.xml.len()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fragment(format: PayloadFormat, text: &str) -> Payload {
        Payload::new(format, text.as_bytes().to_vec())
    }

    #[test]
    fn fragments_are_joined_in_order() {
        let mut collector = Collector::new(64);
        collector.push(fragment(PayloadFormat::Mt940, ":20:STA")).unwrap();
        collector.push(fragment(PayloadFormat::Mt940, "RTUMS\r\n")).unwrap();
        let payload = collector.finish().unwrap();
        assert_eq!(payload.bytes(), b":20:STARTUMS\r\n");
        assert_eq!(payload.format(), &PayloadFormat::Mt940);
    }

    #[test]
    fn an_empty_collector_yields_nothing() {
        assert!(Collector::new(1).finish().is_none());
    }

    #[test]
    fn the_size_limit_holds_and_a_refused_fragment_changes_nothing() {
        let mut collector = Collector::new(5);
        collector.push(fragment(PayloadFormat::Mt940, "abc")).unwrap();
        let error = collector.push(fragment(PayloadFormat::Mt940, "def")).unwrap_err();
        assert_eq!(error, CollectError::Limit(LimitExceeded::new(LimitKind::PayloadLen, 5)));
        collector.push(fragment(PayloadFormat::Mt940, "de")).unwrap();
        assert_eq!(collector.finish().unwrap().bytes(), b"abcde");
    }

    #[test]
    fn a_format_change_is_refused() {
        let mut collector = Collector::new(64);
        collector.push(fragment(PayloadFormat::Mt940, "a")).unwrap();
        assert_eq!(collector.push(fragment(PayloadFormat::Mt942, "b")).unwrap_err(), CollectError::FormatChanged);
    }

    #[test]
    fn debug_shows_no_content() {
        let text = format!("{:?}", fragment(PayloadFormat::Pdf, "secret statement"));
        assert!(!text.contains("secret"), "{text}");
    }
}
