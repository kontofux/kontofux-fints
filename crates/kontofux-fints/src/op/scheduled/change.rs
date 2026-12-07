//! Changing (`HKCSA`) and deleting (`HKCSL`) a pending scheduled transfer
//! the bank listed, or one known by its order id
//! ([`PendingTransfer::from_order_id`]) [Messages C.10.2.2.2, C.10.2.2.4].

use super::list::PendingTransfer;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::payment::{self, Dated};
use crate::op::receipt::OrderReceipt;
use crate::payload::{Payload, PayloadFormat, SepaDocument};
use crate::sealed;
use crate::types::{OrderRef, SepaDescriptor};
use crate::v3::segment::business::OrderId as WireOrderId;
use crate::v3::segment::business::scheduled::{HicsaV1, HicslsV1, Hkcsa, HkcsaV1, Hkcsl, HkcslV1};
use crate::v3::segment::element::Bytes;
use crate::v3::segment::{EncodeError, Family};

/// Changes a pending scheduled transfer as the bank listed it (`HKCSA`):
/// the whole new transfer, with its execution date, in the schema it was
/// listed in (for one known only by its id: the schema of the new
/// document), by its order id [Messages C.10.2.2.2]. A transfer listed
/// without an order id, or in another schema, is refused before sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifyScheduledTransfer {
    transfer: PendingTransfer,
    document: SepaDocument,
    reference: Option<OrderRef>,
}

impl ModifyScheduledTransfer {
    /// Replaces `transfer`, as the bank listed it
    /// ([`super::ScheduledTransfers`]), by `document`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// # let document = fixtures::transfer_document(1250, "RENT-2026-12");
    /// use kontofux_fints::op::{ModifyScheduledTransfer, ScheduledTransfers};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, ScheduledTransfers::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, ModifyScheduledTransfer::new(item, document.clone()))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(transfer: &PendingTransfer, document: SepaDocument) -> Self {
        Self { transfer: transfer.clone(), document, reference: None }
    }

    /// Gives the change the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The transfer as the bank listed it.
    pub fn transfer(&self) -> &PendingTransfer {
        &self.transfer
    }

    /// The new document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }
}

impl sealed::Sealed for ModifyScheduledTransfer {}

impl Operation for ModifyScheduledTransfer {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ModifyScheduledTransfer;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCSA` 1 with the account, the descriptor of the new document (the
    /// listed one, where the transfer was listed), the new document (one
    /// transfer with an execution date) and the order id; an
    /// order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkcsa>()?;
        let account = self.transfer.account();
        cx.permitted(account, Hkcsa::ID)?;
        payment::accepted_schema(&self.document, cx, Hkcsa::ID)?;
        payment::single(&self.document, "transactions", Some(Dated::Always))?;
        if listed_schema(&self.transfer).is_some_and(|listed| listed != self.document.descriptor()) {
            let what = "a schema other than the one the transfer was listed in";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcsa::ID, what }));
        }
        let order_id = order_id(&self.transfer)?;
        let segment = HkcsaV1 {
            account: kti(account, cx)?,
            descriptor: self.document.descriptor().clone(),
            document: payment::document(&self.document)?,
            order_id: order_id.clone(),
        };
        Ok(Plan::new(Hkcsa::ID).acting_on(order_id.as_str()).segment(segment))
    }

    /// `HICSA`: the transfer's order id from now on.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let order_id = answer.responses::<HicsaV1>()?.into_iter().next().map(|hicsa| hicsa.order_id);
        let acted_on = || answer.acted_on().and_then(|id| WireOrderId::new(id).ok());
        Ok(payment::receipt(answer, order_id.or_else(acted_on).as_ref()))
    }
}

/// Deletes a pending scheduled transfer as the bank listed it (`HKCSL`),
/// by its order id, with its document where the bank asks for it ("Senden
/// der Auftragsdaten erforderlich") [Messages C.10.2.2.4]. A transfer
/// listed without an order id cannot be deleted by FinTS, nor one known
/// only by its id at a bank that asks for the data: refused before
/// sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteScheduledTransfer {
    transfer: PendingTransfer,
    reference: Option<OrderRef>,
}

impl DeleteScheduledTransfer {
    /// Deletes `transfer`, as the bank listed it
    /// ([`super::ScheduledTransfers`]).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// use kontofux_fints::op::{DeleteScheduledTransfer, ScheduledTransfers};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, ScheduledTransfers::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, DeleteScheduledTransfer::new(item))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(transfer: &PendingTransfer) -> Self {
        Self { transfer: transfer.clone(), reference: None }
    }

    /// Gives the deletion the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The transfer as the bank listed it.
    pub fn transfer(&self) -> &PendingTransfer {
        &self.transfer
    }
}

impl sealed::Sealed for DeleteScheduledTransfer {}

impl Operation for DeleteScheduledTransfer {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::DeleteScheduledTransfer;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCSL` 1 with the order id, and with the listed descriptor and
    /// document exactly where the bank requires them (refused for a
    /// transfer known only by its id then); an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkcsl>()?;
        let account = self.transfer.account();
        cx.permitted(account, Hkcsl::ID)?;
        let order_id = order_id(&self.transfer)?;
        let required = cx.parameters::<HicslsV1>().is_some_and(|hicsls| hicsls.parameters.order_data_required);
        let (descriptor, document) = match (required, &self.transfer.document) {
            (false, _) => (None, None),
            (true, Some(listed)) => (listed_schema(&self.transfer).cloned(), Some(listed_document(listed)?)),
            (true, None) => {
                let what = "a deletion without the transfer's data, which the bank asks for: list the transfers";
                return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcsl::ID, what }));
            }
        };
        let segment = HkcslV1 { account: kti(account, cx)?, descriptor, document, order_id: order_id.clone() };
        Ok(Plan::new(Hkcsl::ID).acting_on(order_id.as_str()).segment(segment))
    }

    /// No data segment answers [Messages C.10.2.2.4]: the receipt names
    /// the order id of the deleted transfer.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let acted_on = answer.acted_on().and_then(|id| WireOrderId::new(id).ok());
        Ok(payment::receipt(answer, acted_on.as_ref()))
    }
}

/// The order id a change or a deletion must name [Messages C.10.2.2.2,
/// C.10.2.2.4].
fn order_id(transfer: &PendingTransfer) -> Result<WireOrderId, Error> {
    let order_id = transfer.order_id().ok_or(Error::Invalid(EncodeError::Missing { field: "order_id" }))?;
    WireOrderId::new(order_id.as_str()).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "order_id" }))
}

/// The schema the transfer was listed in; `None` for one known only by its
/// id.
fn listed_schema(transfer: &PendingTransfer) -> Option<&SepaDescriptor> {
    match transfer.document()?.format() {
        PayloadFormat::Sepa(descriptor) => Some(descriptor),
        _ => None,
    }
}

/// The listed document, as the deletion sends it back.
fn listed_document(listed: &Payload) -> Result<Bytes, Error> {
    Bytes::new(listed.bytes().to_vec()).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "document" }))
}
