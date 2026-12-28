//! The results that carry return codes: replies and rejections.

use std::fmt;
use std::sync::Arc;

use super::FeedbackSet;
use crate::compat::{Deviation, Quirk};
use crate::store;
use crate::types::{IntentId, SegmentId, Touchdown};

/// The result of a successful exchange, with everything the bank said and
/// everything the library noticed while reading it.
///
/// Created by the library ([`Reply::new`] and the `with_*` methods exist
/// for test kits and the convenience layer) and read through its accessors,
/// so it can grow without breaking a caller.
///
/// ```
/// use kontofux_fints::feedback::Reply;
///
/// let reply = Reply::new(42);
/// assert_eq!(*reply.value(), 42);
/// assert!(reply.diagnostics().is_empty() && reply.touchdown().is_none());
/// assert_eq!(reply.into_value(), 42);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply<T> {
    /// The typed result.
    pub(crate) value: T,
    /// Every return code of the bank's message.
    pub(crate) feedback: FeedbackSet,
    /// Every accepted deviation from the standard in the bank's message.
    pub(crate) deviations: Vec<Deviation>,
    /// The compatibility rules that were in effect for the exchange.
    pub(crate) quirks: Vec<Quirk>,
    /// Set when the bank cut the response (code 3040): the point from which a
    /// repeated request continues. Only valid in the same dialog.
    pub(crate) touchdown: Option<Touchdown>,
    /// What went wrong *beside* this successful result: the result is
    /// incomplete ([`Diagnostic::Incomplete`]; check it before showing a
    /// list as all there is), or, in a driver, the dialog opened for the
    /// request could not be ended or the result could not be saved.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// The bank's messages to the user (`HIKIM`, Formals C.3.2.5) in the
    /// answer to a dialog initialisation: show them. Banks announce the end
    /// of a TAN method or of an access path this way.
    pub(crate) bank_messages: Vec<BankMessage>,
    /// The record of the order the bank accepted with this reply, if a
    /// driver kept one: the entry of `Access::accepted_orders`. Acknowledge
    /// it with `Access::acknowledge` once the application has taken note of
    /// the order; until then it stays in the record (and counts against
    /// its capacity). `None` for anything that is no order, and in a
    /// dialog used without a driver.
    pub(crate) intent: Option<IntentId>,
}

/// A message of the bank to the user ("Kreditinstitutsmeldung", `HIKIM`,
/// Formals C.3.2.5): free text, never interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankMessage {
    subject: String,
    text: String,
}

impl BankMessage {
    pub(crate) fn new(subject: String, text: String) -> Self {
        Self { subject, text }
    }

    /// The subject ("Betreff").
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The text, exactly as the bank sent it.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// Something that went wrong beside a successful result. The result itself
/// is valid: a driver reports these instead of turning a bank answer it
/// already has into an error.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Diagnostic {
    /// The dialog that a driver opened for this one request (anonymous
    /// dialog, synchronisation, TAN media) could not be ended. The bank will
    /// time it out.
    DialogEnd(EndFailure),
    /// The driver has a store, and writing the record after this answer
    /// failed. Nothing is lost in memory; what the store holds is older
    /// (docs/ARCHITECTURE.md §11.1). `Access::save` tries again.
    NotSaved(store::Kind),
    /// The result is not all the bank holds: what is there is valid, but an
    /// application must not present it as complete (docs/API.md §4.3; the
    /// convenience crate makes it an error by default).
    Incomplete(Incomplete),
}

/// How a result is incomplete.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Incomplete {
    /// Entries of a list the bank sent in `segment` were left out: they
    /// could not be read (each is also a
    /// [`DeviationKind::UnreadableEntry`](crate::compat::DeviationKind::UnreadableEntry))
    /// or the library cannot represent them (an account without IBAN or
    /// number, a schedule outside the standard's ranges), or, for standing
    /// orders and scheduled transfers, the bank sent them in a segment
    /// version the library does not know.
    EntriesLeftOut {
        /// The segment that listed them.
        segment: SegmentId,
        /// How many were left out.
        count: u32,
    },
    /// The bank cut its answer (code 3040, Formals B.6.3) without a
    /// continuation point ("Aufsetzpunkt") the library can send back: the
    /// rest cannot be requested. For standing orders and scheduled transfers
    /// also where it says without 3040 that this is not all (3000, 3080).
    CutWithoutContinuation,
}

impl Incomplete {
    /// `count` entries of `segment` left out.
    pub(crate) fn left_out(segment: SegmentId, count: usize) -> Self {
        Self::EntriesLeftOut { segment, count: u32::try_from(count).unwrap_or(u32::MAX) }
    }
}

/// Why a dialog could not be ended after its request had succeeded.
///
/// Keeps the error itself, not a description of it: from a
/// driver it is a [`crate::Error`], to be had with
/// `failure.error().downcast_ref::<kontofux_fints::Error>()`, with its
/// fate, its remedy and its sources. Two failures are equal if they are the
/// same error, or say the same with the same return codes.
#[derive(Debug, Clone)]
pub struct EndFailure {
    error: Arc<dyn std::error::Error + Send + Sync + 'static>,
    feedback: FeedbackSet,
}

impl EndFailure {
    /// A failure with its error and the bank's return codes, if the bank
    /// answered.
    pub fn new(error: impl std::error::Error + Send + Sync + 'static, feedback: FeedbackSet) -> Self {
        Self { error: Arc::new(error), feedback }
    }

    /// What failed: from a driver, a [`crate::Error`].
    pub fn error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        self.error.as_ref()
    }

    /// The bank's return codes, if it answered the dialog end.
    pub fn feedback(&self) -> &FeedbackSet {
        &self.feedback
    }
}

impl PartialEq for EndFailure {
    fn eq(&self, other: &Self) -> bool {
        let same = Arc::ptr_eq(&self.error, &other.error) || self.error.to_string() == other.error.to_string();
        same && self.feedback == other.feedback
    }
}

impl Eq for EndFailure {}

impl<T> Reply<T> {
    /// A reply with a value and nothing else.
    pub fn new(value: T) -> Self {
        Self {
            value,
            feedback: FeedbackSet::new(),
            deviations: Vec::new(),
            quirks: Vec::new(),
            bank_messages: Vec::new(),
            touchdown: None,
            diagnostics: Vec::new(),
            intent: None,
        }
    }

    /// Replaces the return codes.
    #[must_use]
    pub fn with_feedback(mut self, feedback: FeedbackSet) -> Self {
        self.feedback = feedback;
        self
    }

    /// Replaces the continuation point.
    #[must_use]
    pub fn with_touchdown(mut self, touchdown: Option<Touchdown>) -> Self {
        self.touchdown = touchdown;
        self
    }

    /// Adds a diagnostic: something that went wrong beside the result.
    pub fn push_diagnostic(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    /// Adds what the bank said on a later page of the same request: its
    /// return codes, deviations, diagnostics and messages after the ones
    /// here; its compatibility rules and its continuation point instead of
    /// the ones here.
    pub fn append(&mut self, later: Reply<()>) {
        later.feedback.iter().cloned().for_each(|feedback| self.feedback.push(feedback));
        self.deviations.extend(later.deviations);
        self.quirks = later.quirks;
        self.touchdown = later.touchdown;
        self.diagnostics.extend(later.diagnostics);
        self.bank_messages.extend(later.bank_messages);
    }

    /// The typed result.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// The typed result, mutably.
    pub fn value_mut(&mut self) -> &mut T {
        &mut self.value
    }

    /// The typed result, taken out; everything else is dropped.
    pub fn into_value(self) -> T {
        self.value
    }

    /// Every return code of the bank's message.
    pub fn feedback(&self) -> &FeedbackSet {
        &self.feedback
    }

    /// Every accepted deviation from the standard in the bank's message.
    pub fn deviations(&self) -> &[Deviation] {
        &self.deviations
    }

    /// The compatibility rules that were in effect for the exchange.
    pub fn quirks(&self) -> &[Quirk] {
        &self.quirks
    }

    /// Set when the bank cut the response (code 3040): the point from which
    /// a repeated request continues. Only valid in the same dialog.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }

    /// What went wrong *beside* this successful result: the result is
    /// incomplete ([`Diagnostic::Incomplete`]; check it before showing a
    /// list as all there is), or, in a driver, the dialog opened for the
    /// request could not be ended or the result could not be saved.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The bank's messages to the user (`HIKIM`, Formals C.3.2.5) in the
    /// answer to a dialog initialisation: show them. Banks announce the end
    /// of a TAN method or of an access path this way.
    pub fn bank_messages(&self) -> &[BankMessage] {
        &self.bank_messages
    }

    /// The record of the order the bank accepted with this reply, if a
    /// driver kept one: the entry of `Access::accepted_orders`. Acknowledge
    /// it with `Access::acknowledge` once the application has taken note of
    /// the order; until then it stays in the record (and counts against its
    /// capacity). `None` for anything that is no order, and in a dialog used
    /// without a driver.
    pub fn intent(&self) -> Option<IntentId> {
        self.intent
    }

    /// Converts the value and keeps everything else.
    pub fn map<U>(self, convert: impl FnOnce(T) -> U) -> Reply<U> {
        Reply {
            value: convert(self.value),
            feedback: self.feedback,
            deviations: self.deviations,
            quirks: self.quirks,
            touchdown: self.touchdown,
            diagnostics: self.diagnostics,
            bank_messages: self.bank_messages,
            intent: self.intent,
        }
    }
}

/// The bank declined an order, or declined to deliver what was asked
/// (3010 "not available" without the result [Codes B.3]). The order was
/// not executed. The dialog is still open, unless the bank refused the
/// whole message and ended the dialog with it ([`Rejection::dialog_ended`]).
///
/// Carries every return code of the bank's message; the ones of class
/// [`Class::Error`](super::Class::Error) say why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    feedback: FeedbackSet,
    deviations: Vec<Deviation>,
    dialog_ended: bool,
}

impl Rejection {
    /// A rejection with the bank's return codes.
    pub fn new(feedback: FeedbackSet, deviations: Vec<Deviation>) -> Self {
        Self { feedback, deviations, dialog_ended: false }
    }

    /// The same rejection by a refusal of the whole message that ended the
    /// dialog [Formals B.7.5.2].
    #[must_use]
    pub(crate) fn ending_dialog(mut self) -> Self {
        self.dialog_ended = true;
        self
    }

    /// Whether the bank refused the whole message that carried the order
    /// and the dialog ended with it ([`crate::Error::dialog`] is then
    /// [`DialogFate::Closed`](crate::error::DialogFate::Closed)).
    pub fn dialog_ended(&self) -> bool {
        self.dialog_ended
    }

    /// Every return code of the bank's message.
    pub fn feedback(&self) -> &FeedbackSet {
        &self.feedback
    }

    /// Every accepted deviation from the standard in the bank's message.
    pub fn deviations(&self) -> &[Deviation] {
        &self.deviations
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the bank rejected the order")?;
        for (index, feedback) in self.feedback.errors().enumerate() {
            write!(f, "{} {feedback}", if index == 0 { ":" } else { ";" })?;
        }
        Ok(())
    }
}

impl std::error::Error for Rejection {}
