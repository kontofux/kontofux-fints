//! Suspending a standing order the bank listed: `HKCDU` 1 or 2 [Messages
//! C.10.2.3.3, CR0540 A.1.1.1.3].

use super::change::order_id;
use super::{StandingOrder, Suspension, details};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::payment;
use crate::op::receipt::OrderReceipt;
use crate::sealed;
use crate::types::{Date, OrderRef};
use crate::v3::segment::business::standing::{
    HicduV1, HicduV2, HicdusV1, HicdusV2, Hkcdu, HkcduV1, HkcduV2, SuspendParameters,
};
use crate::v3::segment::element::Bytes;
use crate::v3::segment::{EncodeError, Family};

/// Suspends a standing order the bank listed (`HKCDU`) [Messages
/// C.10.2.3.3]: some of its executions are skipped, or executed with
/// another amount ([`Suspension`]). A suspension applies from the next
/// execution, or is entered on a date the bank allows ([`Self::entered`]).
/// As a rule it cannot be revoked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuspendStandingOrder {
    order: StandingOrder,
    suspension: Suspension,
    entered: Option<Date>,
    reference: Option<OrderRef>,
}

impl SuspendStandingOrder {
    /// Suspends `order`, as the bank listed it, as `suspension` says.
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
    /// use kontofux_fints::op::{StandingOrders, SuspendStandingOrder, Suspension};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, StandingOrders::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, SuspendStandingOrder::new(item, Suspension::up_to(fixtures::date(8, 31))))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(order: &StandingOrder, suspension: Suspension) -> Self {
        Self { order: order.clone(), suspension, entered: None, reference: None }
    }

    /// Enters the suspension on `date` (a dated suspension, the
    /// "Ausführungsdatum" of `HKCDU`). Only where the bank allows it
    /// ("Anzahl terminierter Aussetzungen" >= 1 in `HICDUS`); otherwise
    /// refused before sending.
    #[must_use]
    pub fn entered(mut self, date: Date) -> Self {
        self.entered = Some(date);
        self
    }

    /// Gives the suspension the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The order as the bank listed it.
    pub fn order(&self) -> &StandingOrder {
        &self.order
    }

    /// The suspension.
    pub fn suspension(&self) -> &Suspension {
        &self.suspension
    }
}

impl sealed::Sealed for SuspendStandingOrder {}

impl Operation for SuspendStandingOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::SuspendStandingOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCDU` 2 or 1, the highest version both sides support, with the
    /// order as the bank listed it (schema, document, id, details) and the
    /// suspension; what `HICDUS` forbids (a dated suspension, a yearly one,
    /// a different amount, the way the end is given) is refused before
    /// sending [Messages C.10.2.3.3, CR0540 A.1.1.1.3].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkcdu>()?;
        let account = self.order.account();
        cx.permitted(account, Hkcdu::ID)?;
        let parameters = match version {
            2 => cx.parameters::<HicdusV2>().map(|hicdus| hicdus.parameters.common()),
            _ => cx.parameters::<HicdusV1>().map(|hicdus| hicdus.parameters),
        };
        if let Some(parameters) = parameters {
            self.allowed(&parameters)?;
        }
        let (Some(descriptor), Some(listed)) = (self.order.descriptor().cloned(), self.order.document()) else {
            let what = "suspending an order known only by its id: list the orders";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdu::ID, what }));
        };
        let document = Bytes::new(listed.bytes().to_vec())
            .map_err(|_| Error::Invalid(EncodeError::Invalid { field: "document" }))?;
        let segment = HkcduV1 {
            account: kti(account, cx)?,
            descriptor,
            document,
            execution_date: self.entered,
            order_id: order_id(&self.order)?,
            details: details(self.order.schedule())?,
            suspension: self.suspension.wire()?,
        };
        let plan = Plan::new(Hkcdu::ID);
        if version == 2 {
            let mut segment = HkcduV2::from(segment);
            segment.details.time = self.order.time;
            return Ok(plan.segment(segment));
        }
        Ok(plan.segment(segment))
    }

    /// `HICDU` in the version of the request: the order's id from now on.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let first = answer.responses::<HicduV1>()?.into_iter().next().map(|hicdu| hicdu.order_id);
        let order_id = match first {
            Some(order_id) => Some(order_id),
            None => answer.responses::<HicduV2>()?.into_iter().next().map(|hicdu| hicdu.order_id),
        };
        Ok(payment::receipt(answer, order_id.as_ref()))
    }
}

impl SuspendStandingOrder {
    /// Refuses what the bank's parameters do not allow [Messages D
    /// "Parameter SEPA-Dauerauftrag aussetzen"].
    fn allowed(&self, parameters: &SuspendParameters) -> Result<(), Error> {
        let suspension = &self.suspension;
        let refused = |what| Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdu::ID, what }));
        if self.entered.is_some() && parameters.max_scheduled_suspensions.get() == 0 {
            return refused("a suspension entered on a date");
        }
        if suspension.is_yearly() && !parameters.yearly_allowed {
            return refused("a yearly suspension");
        }
        if suspension.amount().is_some() && !parameters.different_amount_allowed {
            return refused("a different amount while suspended");
        }
        // Aussetzungseingabe: 1 "Aussetzen bis", 2 "Anzahl Aussetzungen", 3 both.
        let end_input = parameters.end_input.get();
        if suspension.until().is_some() && end_input == 2 {
            return refused("a suspension until a date");
        }
        if suspension.count().is_some() && end_input == 1 {
            return refused("a suspension for a number of executions");
        }
        Ok(())
    }
}
