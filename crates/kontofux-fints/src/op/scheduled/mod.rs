//! Scheduled SEPA credit transfers [Messages C.10.2.2]: submitting one
//! (`HKCSE`, this module), listing the pending ones (`HKCSB`, [`list`]),
//! changing and deleting one (`HKCSA`, `HKCSL`, [`change`]).

mod change;
mod list;

pub use self::change::{DeleteScheduledTransfer, ModifyScheduledTransfer};
pub use self::list::{PendingTransfer, ScheduledTransfers};

use super::address::kti;
use super::payment::{self, Dated, accepted_schema};
use super::receipt::OrderReceipt;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::types::{AccountRef, OrderRef};
use crate::v3::segment::Family;
use crate::v3::segment::business::scheduled::{HicseV1, Hkcse, HkcseV1};

/// Submits a single SEPA credit transfer for execution on a future date
/// (`HKCSE`). The date is part of the pain.001 document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledTransfer {
    account: AccountRef,
    document: SepaDocument,
    reference: Option<OrderRef>,
}

impl ScheduledTransfer {
    /// A scheduled transfer from `account` as described by `document`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// # let document = fixtures::transfer_document(1250, "RENT-2026-12");
    /// use kontofux_fints::op::ScheduledTransfer;
    ///
    /// // `document` is a pain.001 with the date of execution (`ReqdExctnDt`).
    /// let step = access.execute(&credentials, ScheduledTransfer::new(account, document))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument) -> Self {
        Self { account: account.into(), document, reference: None }
    }

    /// Gives the order the application's own reference
    /// ([`OrderRef`]): never sent to the bank, but carried on the request,
    /// in every challenge and in a driver's stored record, so that the
    /// order can be matched to the application's payment after a lost
    /// answer or a restart. Use a new reference for every order.
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The account to debit.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The pain.001 document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }
}

impl sealed::Sealed for ScheduledTransfer {}

impl Operation for ScheduledTransfer {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ScheduledTransfer;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCSE` 1: like `HKCCS`, the date is in the document [Messages
    /// C.10.2.2.1]. Whether it lies within the bank's lead times is the
    /// bank's check (9210).
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkcse>()?;
        cx.permitted(&self.account, Hkcse::ID)?;
        payment::single(&self.document, "transactions", Some(Dated::Always))?;
        let descriptor = accepted_schema(&self.document, cx, Hkcse::ID)?;
        let segment =
            HkcseV1 { account: kti(&self.account, cx)?, descriptor, document: payment::document(&self.document)? };
        Ok(Plan::new(Hkcse::ID).segment(segment))
    }

    /// `HICSE`: the order id, needed to change or delete the transfer, if
    /// the bank assigns it at once; the processing reference of 3070
    /// otherwise [Messages C.10.2.2.1].
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let order_id = answer.responses::<HicseV1>()?.into_iter().find_map(|hicse| hicse.order_id);
        Ok(payment::receipt(answer, order_id.as_ref()))
    }
}
