//! What the mock bank saw and did: the test's view of the bank's side.
//!
//! Tests use it to check the promises that cannot be seen from the
//! library's side alone: that cancelling sent nothing, that an order was
//! executed exactly once, that a confirmed payee check resubmitted the
//! identical order, that a dialog was ended.

use std::collections::HashMap;

use kontofux_fints::types::{Date, Iban, SegmentId, SepaDescriptor, TanMediumName, TanMethodId};

use super::services::ServicesLog;
use super::transaction::Transaction;

/// One message the bank received.
#[derive(Clone, PartialEq, Eq)]
pub struct ReceivedMessage {
    pub(crate) dialog: Option<String>,
    pub(crate) number: u32,
    pub(crate) segments: Vec<SegmentId>,
    /// The bytes of each segment of `segments`, in the same order.
    pub(crate) bytes: Vec<Vec<u8>>,
}

impl ReceivedMessage {
    /// The dialog id the message named; `None` for a dialog initialisation.
    pub fn dialog(&self) -> Option<&str> {
        self.dialog.as_deref()
    }

    /// The message number [Formals B.5.2].
    pub fn number(&self) -> u32 {
        self.number
    }

    /// The segment ids of the message's content, without the envelope
    /// (`HNHBK`, `HNSHK`, `HNVSK`, `HNVSD`, `HNSHA`, `HNHBS`).
    pub fn segments(&self) -> &[SegmentId] {
        &self.segments
    }

    /// Whether the message contains a segment with this id.
    pub fn contains(&self, id: &str) -> bool {
        self.segments.iter().any(|segment| segment.as_str() == id)
    }

    /// The bytes of the first segment with this id, as the client wrote
    /// it: for tests of what the library sends (version, account form,
    /// formats named).
    pub fn segment(&self, id: &str) -> Option<&[u8]> {
        let index = self.segments.iter().position(|segment| segment.as_str() == id)?;
        self.bytes.get(index).map(Vec::as_slice)
    }
}

/// The message's content may be personal: ids only.
impl std::fmt::Debug for ReceivedMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReceivedMessage").field("number", &self.number).field("segments", &self.segments).finish()
    }
}

/// An order the bank executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutedOrder {
    pub(crate) transaction: Transaction,
    pub(crate) account: Iban,
    pub(crate) document: Vec<u8>,
    pub(crate) order_id: String,
    pub(crate) payee_confirmed: bool,
    pub(crate) payee_waived: bool,
    pub(crate) converted: bool,
    pub(crate) effective: Option<Date>,
}

impl ExecutedOrder {
    /// What kind of order it was.
    pub fn transaction(&self) -> Transaction {
        self.transaction
    }

    /// The account debited.
    pub fn account(&self) -> &Iban {
        &self.account
    }

    /// The pain document as the bank received it (empty for a deletion).
    pub fn document(&self) -> &[u8] {
        &self.document
    }

    /// The id the bank gave the order ("Auftragsidentifikation").
    pub fn order_id(&self) -> &str {
        &self.order_id
    }

    /// Whether the order was executed after the user confirmed a payee
    /// check (`HKVPA`) [VOP C.10.7.1.2].
    pub fn payee_confirmed(&self) -> bool {
        self.payee_confirmed
    }

    /// Whether the order came with the Verification of Payee waived
    /// (`HKVOO`) [VOP C.10.7.2].
    pub fn payee_waived(&self) -> bool {
        self.payee_waived
    }

    /// Whether an instant payment was executed as a standard credit
    /// transfer (return code 3270) [Messages C.10.2.9.1.2].
    pub fn converted(&self) -> bool {
        self.converted
    }

    /// The date a dated change or deletion of a standing order takes effect
    /// from ("Ausführungsdatum" of `HKCDN`, `HKCDL`); `None` for one that
    /// takes effect at once or with the next execution.
    pub fn effective(&self) -> Option<Date> {
        self.effective
    }
}

/// The bank's side of everything that happened so far. A snapshot:
/// [`super::MockBank::ledger`] takes a new one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ledger {
    pub(crate) messages: Vec<ReceivedMessage>,
    pub(crate) dialogs_opened: u32,
    pub(crate) anonymous_dialogs: u32,
    pub(crate) dialogs_ended: u32,
    pub(crate) system_ids_issued: u32,
    pub(crate) submissions: HashMap<Transaction, u32>,
    pub(crate) executed: Vec<ExecutedOrder>,
    pub(crate) status_requests: u32,
    pub(crate) payee_checks: u32,
    pub(crate) payee_confirmations: u32,
    pub(crate) tan_methods_used: Vec<TanMethodId>,
    pub(crate) tan_media_named: Vec<TanMediumName>,
    pub(crate) camt_schemas_named: Vec<Vec<SepaDescriptor>>,
    pub(crate) instant_status_queries: u32,
    pub(crate) payee_opt_outs: u32,
    pub(crate) refused_pins: u32,
    pub(crate) services: ServicesLog,
}

impl Ledger {
    /// What the bank recorded about the account services: statements
    /// delivered and acknowledged, PIN and TAN-medium management.
    pub fn services(&self) -> &ServicesLog {
        &self.services
    }

    /// Every message the bank received, in order. A request the transport
    /// did not deliver ([`super::Fault::ConnectionLost`] with `NotSent`) is
    /// not among them.
    pub fn messages(&self) -> &[ReceivedMessage] {
        &self.messages
    }

    /// The bytes of every segment with this id the bank received, in
    /// order.
    pub fn sent(&self, id: &str) -> Vec<&[u8]> {
        self.messages.iter().filter_map(|message| message.segment(id)).collect()
    }

    /// How many dialogs were opened, anonymous ones included.
    pub fn dialogs_opened(&self) -> u32 {
        self.dialogs_opened
    }

    /// How many of the opened dialogs were anonymous [Formals C.5].
    pub fn anonymous_dialogs(&self) -> u32 {
        self.anonymous_dialogs
    }

    /// How many dialogs the client ended with `HKEND` [Formals C.4].
    pub fn dialogs_ended(&self) -> u32 {
        self.dialogs_ended
    }

    /// How many system ids the bank assigned [Formals C.8].
    pub fn system_ids_issued(&self) -> u32 {
        self.system_ids_issued
    }

    /// How often the request segment of `transaction` arrived, resubmissions
    /// after a payee check included.
    pub fn submissions(&self, transaction: Transaction) -> u32 {
        self.submissions.get(&transaction).copied().unwrap_or(0)
    }

    /// The orders the bank executed, in order.
    pub fn executed(&self) -> &[ExecutedOrder] {
        &self.executed
    }

    /// How many messages the bank refused for a wrong PIN (9942 for
    /// `HNSHA`) [Codes B.4]. A real bank locks the access after a few.
    pub fn refused_pins(&self) -> u32 {
        self.refused_pins
    }

    /// How many status requests of decoupled approvals arrived (`HKTAN`
    /// process step S) [PINTAN B.4.2.2].
    pub fn status_requests(&self) -> u32 {
        self.status_requests
    }

    /// How many payee checks were requested (`HKVPP`) [VOP C.10.7.1.1].
    pub fn payee_checks(&self) -> u32 {
        self.payee_checks
    }

    /// How many payee checks were confirmed (`HKVPA`) [VOP C.10.7.1.2].
    pub fn payee_confirmations(&self) -> u32 {
        self.payee_confirmations
    }

    /// The TAN method named in each authenticated dialog initialisation, in
    /// order [PINTAN B.4.3].
    pub fn tan_methods_used(&self) -> &[TanMethodId] {
        &self.tan_methods_used
    }

    /// The TAN medium named in each `HKTAN` that named one, in order.
    pub fn tan_media_named(&self) -> &[TanMediumName] {
        &self.tan_media_named
    }

    /// The camt versions each `HKCAZ` named ("Unterstützte camt-messages"),
    /// in order [Messages C.2.3.1.1.1].
    pub fn camt_schemas_named(&self) -> &[Vec<SepaDescriptor>] {
        &self.camt_schemas_named
    }

    /// How many instant payment status queries (`HKIPS`) arrived
    /// [Messages C.10.2.9.2].
    pub fn instant_status_queries(&self) -> u32 {
        self.instant_status_queries
    }

    /// How many orders arrived with the Verification of Payee waived
    /// (`HKVOO`) [VOP C.10.7.2].
    pub fn payee_opt_outs(&self) -> u32 {
        self.payee_opt_outs
    }
}
