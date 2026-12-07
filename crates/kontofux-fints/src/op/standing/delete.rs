//! Deleting a standing order the bank listed: `HKCDL` [Messages
//! C.10.2.3.6].

use super::change::order_id;
use super::{StandingOrder, details};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::payment;
use crate::op::receipt::OrderReceipt;
use crate::sealed;
use crate::types::{Date, OrderRef};
use crate::v3::segment::business::standing::{HicdlsV1, HicdlsV2, Hkcdl, HkcdlV1, HkcdlV2};
use crate::v3::segment::element::Bytes;
use crate::v3::segment::{EncodeError, Family};

/// Deletes a standing order the bank listed (`HKCDL`)
/// [Messages C.10.2.3.6]: at once, or from a date the bank allows
/// ([`Self::effective`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteStandingOrder {
    order: StandingOrder,
    effective: Option<Date>,
    reference: Option<OrderRef>,
}

impl DeleteStandingOrder {
    /// Deletes `order`, as the bank listed it.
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
    /// use kontofux_fints::op::{DeleteStandingOrder, StandingOrders};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, StandingOrders::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, DeleteStandingOrder::new(item))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(order: &StandingOrder) -> Self {
        Self { order: order.clone(), effective: None, reference: None }
    }

    /// Ends the order from `date` on (a dated deletion, "Ausführungsdatum"
    /// of `HKCDL`): an execution date of the order, from which it is no
    /// longer executed. Only where the bank allows it ("Löschung
    /// terminierbar" in `HICDLS`); otherwise refused before sending.
    #[must_use]
    pub fn effective(mut self, date: Date) -> Self {
        self.effective = Some(date);
        self
    }

    /// The date the deletion takes effect from, if dated.
    pub fn effective_date(&self) -> Option<Date> {
        self.effective
    }

    /// Gives the deletion the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The order as the bank listed it.
    pub fn order(&self) -> &StandingOrder {
        &self.order
    }
}

impl sealed::Sealed for DeleteStandingOrder {}

impl Operation for DeleteStandingOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::DeleteStandingOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCDL` in version 1 or 2 (the highest both sides support;
    /// [Messages C.10.2.3.6], \[CR0540\] A.1.1.1.6) with the order as the
    /// bank listed it: its schema and document, its id and its details
    /// (with the execution time in version 2), and the date of a dated
    /// deletion where `HICDLS` allows one ("Löschung terminierbar"). An
    /// order known only by its id is sent without schema and document,
    /// which the standard allows unless `HICDLS` asks for the order's data
    /// ("Senden der Auftragsdaten erforderlich"); then it is refused.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkcdl>()?;
        let account = self.order.account();
        cx.permitted(account, Hkcdl::ID)?;
        let parameters = match version {
            2 => cx.parameters::<HicdlsV2>().map(|hicdls| hicdls.parameters.common()),
            _ => cx.parameters::<HicdlsV1>().map(|hicdls| hicdls.parameters),
        };
        let dated = parameters.is_some_and(|parameters| parameters.scheduled_deletion);
        if self.effective.is_some() && !dated {
            let what = "a deletion from a date";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdl::ID, what }));
        }
        let required = parameters.is_some_and(|parameters| parameters.order_data_required);
        let document = match (self.order.document(), required) {
            (Some(listed), _) => Some(
                Bytes::new(listed.bytes().to_vec())
                    .map_err(|_| Error::Invalid(EncodeError::Invalid { field: "document" }))?,
            ),
            (None, false) => None,
            (None, true) => {
                let what = "a deletion without the order's data, which the bank asks for: list the orders";
                return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdl::ID, what }));
            }
        };
        let segment = HkcdlV1 {
            account: kti(account, cx)?,
            descriptor: self.order.descriptor().cloned(),
            document,
            execution_date: self.effective,
            order_id: order_id(&self.order)?,
            details: details(self.order.schedule())?,
        };
        let plan = Plan::new(Hkcdl::ID);
        if version == 2 {
            let mut segment = HkcdlV2::from(segment);
            segment.details.time = self.order.time;
            return Ok(plan.segment(segment));
        }
        Ok(plan.segment(segment))
    }

    /// The bank answers without a data segment [Messages C.10.2.3.6].
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(payment::receipt(answer, None))
    }
}
