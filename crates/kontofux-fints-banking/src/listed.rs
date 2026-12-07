//! Orders the bank holds as it lists them, with what they pay read from
//! their pain.001 document: the protocol library hands the document over
//! unread; here it is read with
//! `kontofux-fints-formats`, bounded and tolerant like every document.

use std::fmt;

use kontofux_fints::op::{Payload, PendingTransfer, StandingOrder};
use kontofux_fints::types::{Amount, Currency, Date};
use kontofux_fints_formats::pain001::{self, Remittance};
use kontofux_fints_formats::{Diagnostic, Limits, ReadError, Severity};

use crate::orders::{Payment, Transfer};

/// The largest document of one held order read: one transfer is about
/// 2 KiB. Fixed, so that a prepared order reads the same everywhere.
const MAX_DOCUMENT_LEN: usize = 1 << 20;

/// An order the bank holds, as it listed it ([`StandingOrder`] from
/// `standing_orders`, [`PendingTransfer`] from `scheduled_transfers`), with
/// what it pays read from the pain.001 document it was listed with.
///
/// The order itself, with the bank's id, the schedule and the raw document,
/// is [`Listed::order`]: change, suspend or delete it with that. Where the
/// document cannot be read ([`Listed::problem`]), the order is still listed,
/// only [`Listed::payment`] is `None`; a deletion still works.
#[derive(Clone, PartialEq, Eq)]
pub struct Listed<O> {
    order: O,
    content: Result<Content, DocumentProblem>,
}

/// What a listed document says.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Content {
    pub(crate) payment: Payment,
    pub(crate) execution_date: Option<Date>,
    pub(crate) ordering_name: String,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Why the document of a listed order was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentProblem {
    /// The order has no document (one known only by its id).
    Missing,
    /// The document as a whole is unreadable: not pain.001, a schema the
    /// reader does not read, broken, or larger than 1 MiB.
    Unreadable(ReadError),
    /// The document does not hold exactly one transfer the reader could
    /// read: `read` were read, `left_out` could not be (an amount not in
    /// euro, an invalid IBAN).
    Transfers {
        /// The transfers read.
        read: usize,
        /// The transfers left out.
        left_out: usize,
    },
}

impl<O> Listed<O> {
    /// The order as the bank listed it.
    pub fn order(&self) -> &O {
        &self.order
    }

    /// The order, without what was read of its document.
    pub fn into_order(self) -> O {
        self.order
    }

    /// What the order pays: payee name, IBAN and BIC, amount (in euro),
    /// purpose (the unstructured remittance; `None` for none or a
    /// structured creditor reference), end-to-end id (`None` for
    /// `NOTPROVIDED`). `None` where the document was not read.
    pub fn payment(&self) -> Option<&Payment> {
        self.content.as_ref().ok().map(|content| &content.payment)
    }

    /// The execution date the document requests (`ReqdExctnDt`): the date
    /// of a scheduled transfer; for a standing order whatever its bank
    /// writes (often none, then its schedule decides). `None` for
    /// `1999-01-01` ("as soon as possible") or an unread document.
    pub fn execution_date(&self) -> Option<Date> {
        self.content.as_ref().ok().and_then(|content| content.execution_date)
    }

    /// The ordering party's name in the document (`Dbtr/Nm`).
    pub fn ordering_name(&self) -> Option<&str> {
        self.content.as_ref().ok().map(|content| content.ordering_name.as_str())
    }

    /// What the reader tolerated in the document (an element it does not
    /// know, an invalid BIC left out), as
    /// [`statement::Diagnostic`](crate::statement::Diagnostic)s; empty for a
    /// clean or unread one.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.content.as_ref().map_or(&[], |content| content.diagnostics.as_slice())
    }

    /// Why the document was not read; `None` if it was.
    pub fn problem(&self) -> Option<&DocumentProblem> {
        self.content.as_ref().err()
    }

    /// The listed payment as a [`Transfer`] to change the order with:
    /// payee, IBAN, BIC, amount, purpose (sent as it is, it was sent so
    /// before) and end-to-end id. `None` where the document was not read.
    pub fn to_transfer(&self) -> Option<Transfer> {
        let payment = self.payment()?;
        let mut transfer = Transfer::new(payment.name(), payment.iban().clone(), payment.amount()).keep_purpose();
        if let Some(bic) = payment.bic() {
            transfer = transfer.bic(bic.clone());
        }
        if let Some(purpose) = payment.purpose() {
            transfer = transfer.purpose(purpose);
        }
        if let Some(id) = payment.end_to_end_id() {
            transfer = transfer.end_to_end_id(id);
        }
        Some(transfer)
    }
}

impl<O: fmt::Debug> fmt::Debug for Listed<O> {
    /// The order and the payment's amount; names and purposes are the
    /// user's data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listed")
            .field("order", &self.order)
            .field("payment", &self.payment())
            .field("problem", &self.problem())
            .finish_non_exhaustive()
    }
}

/// A listed standing order with its document read.
pub(crate) fn standing_order(order: StandingOrder) -> Listed<StandingOrder> {
    let content = read(order.document());
    Listed { order, content }
}

/// A listed scheduled transfer with its document read.
pub(crate) fn scheduled_transfer(order: PendingTransfer) -> Listed<PendingTransfer> {
    let content = read(order.document());
    Listed { order, content }
}

/// What `document` says: exactly one transfer, read without leaving
/// anything out.
pub(crate) fn read(document: Option<&Payload>) -> Result<Content, DocumentProblem> {
    let document = document.ok_or(DocumentProblem::Missing)?;
    let mut limits = Limits::default();
    limits.max_len = MAX_DOCUMENT_LEN;
    let read = pain001::read(document.bytes(), &limits).map_err(DocumentProblem::Unreadable)?;
    let left_out = read.diagnostics.iter().filter(|found| found.kind.severity() == Severity::Item).count();
    let initiation = read.value;
    let [transfer] = initiation.transfers() else {
        return Err(DocumentProblem::Transfers { read: initiation.transfers().len(), left_out });
    };
    if left_out > 0 {
        return Err(DocumentProblem::Transfers { read: 1, left_out });
    }
    let creditor = transfer.creditor();
    let purpose = match transfer.remittance() {
        Remittance::Unstructured(text) => Some(text.clone()),
        _ => None,
    };
    let payment = Payment {
        name: creditor.name().to_owned(),
        iban: creditor.iban().clone(),
        bic: creditor.bic().cloned(),
        amount: Amount::new(transfer.amount(), Currency::EUR),
        purpose,
        end_to_end_id: transfer.end_to_end_id().map(str::to_owned),
        mandate: None,
    };
    let (execution_date, ordering_name) = (initiation.execution_date(), initiation.debtor().name().to_owned());
    Ok(Content { payment, execution_date, ordering_name, diagnostics: read.diagnostics })
}
