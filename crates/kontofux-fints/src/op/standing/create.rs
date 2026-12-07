//! Creating a standing order: `HKCDE` [Messages C.10.2.3.1].

use super::{AllowedSchedules, details};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::address::kti;
use crate::op::payment;
use crate::op::receipt::OrderReceipt;
use crate::op::schedule::StandingOrderSchedule;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::types::{AccountRef, OrderRef};
use crate::v3::segment::Family;
use crate::v3::segment::business::standing::{HicdeV1, HicdesV1, Hkcde, HkcdeV1};

/// Creates a standing order (`HKCDE`) [Messages C.10.2.3.1]. The receipt
/// carries the bank's order id where the bank assigns one at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateStandingOrder {
    account: AccountRef,
    document: SepaDocument,
    schedule: StandingOrderSchedule,
    reference: Option<OrderRef>,
}

impl CreateStandingOrder {
    /// A standing order from `account`, paying what `document` describes
    /// as `schedule` says.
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
    /// use kontofux_fints::op::{CreateStandingOrder, StandingOrderSchedule};
    ///
    /// let schedule = StandingOrderSchedule::monthly(fixtures::date(1, 1), 1, 1)?;
    /// let step = access.execute(&credentials, CreateStandingOrder::new(account, document, schedule))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument, schedule: StandingOrderSchedule) -> Self {
        Self { account: account.into(), document, schedule, reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]), as
    /// for the payments: never sent, carried on every request, challenge
    /// and stored record of the order.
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

    /// When the order is executed.
    pub fn schedule(&self) -> &StandingOrderSchedule {
        &self.schedule
    }
}

impl sealed::Sealed for CreateStandingOrder {}

impl Operation for CreateStandingOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::CreateStandingOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCDE` 1: account, document and "Dauerauftragdetails"; refused
    /// before sending where the bank's `HICDES` do not allow the rhythm or
    /// the day [Messages C.10.2.3.1].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkcde>()?;
        cx.permitted(&self.account, Hkcde::ID)?;
        let descriptor = payment::accepted_schema(&self.document, cx, Hkcde::ID)?;
        payment::single(&self.document, "transactions", Some(payment::Dated::Never))?;
        if let Some(hicdes) = cx.parameters::<HicdesV1>() {
            let parameters = &hicdes.parameters;
            let allowed = AllowedSchedules {
                monthly_rhythms: &parameters.monthly_rhythms,
                month_days: &parameters.month_days,
                weekly_rhythms: parameters.weekly_rhythms.as_ref(),
                weekdays: parameters.weekdays.as_ref(),
            };
            allowed.check(&self.schedule, Hkcde::ID)?;
        }
        let segment = HkcdeV1 {
            account: kti(&self.account, cx)?,
            descriptor,
            document: payment::document(&self.document)?,
            details: details(&self.schedule)?,
        };
        Ok(Plan::new(Hkcde::ID).segment(segment))
    }

    /// `HICDE`: the order id, where the bank assigns one at once.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let order_id = answer.responses::<HicdeV1>()?.into_iter().find_map(|hicde| hicde.order_id);
        Ok(payment::receipt(answer, order_id.as_ref()))
    }
}
