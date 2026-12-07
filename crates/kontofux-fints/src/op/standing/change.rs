//! Changing a standing order the bank listed: `HKCDN` [Messages
//! C.10.2.3.2].

use super::{AllowedSchedules, StandingOrder, details};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::payment;
use crate::op::receipt::OrderReceipt;
use crate::op::schedule::StandingOrderSchedule;
use crate::op::schemas::same_message;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::state::StandingOrderChanges;
use crate::types::{Date, OrderRef};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::standing::{HicdnV1, HicdnsV1, Hkcdn, HkcdnV1};
use crate::v3::segment::{EncodeError, Family};

/// Changes a standing order the bank listed (`HKCDN`)
/// [Messages C.10.2.3.2].
///
/// A change takes effect with the next execution, or from a date the bank
/// allows ([`Self::effective`]). The whole new pain.001 document is sent,
/// in the schema of the listed one [Messages C.10.2.3.2].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifyStandingOrder {
    order: StandingOrder,
    document: SepaDocument,
    schedule: StandingOrderSchedule,
    effective: Option<Date>,
    reference: Option<OrderRef>,
}

impl ModifyStandingOrder {
    /// Replaces payment and schedule of `order`, as the bank listed it.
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
    /// use kontofux_fints::op::{ModifyStandingOrder, StandingOrderSchedule, StandingOrders};
    ///
    /// let schedule = StandingOrderSchedule::monthly(fixtures::date(1, 1), 1, 15)?;
    /// let Step::Done(listed) = access.execute(&credentials, StandingOrders::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, ModifyStandingOrder::new(item, document.clone(), schedule.clone()))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(order: &StandingOrder, document: SepaDocument, schedule: StandingOrderSchedule) -> Self {
        Self { order: order.clone(), document, schedule, effective: None, reference: None }
    }

    /// Makes the change take effect from `date` (a dated change,
    /// "Ausführungsdatum" of `HKCDN`): an execution date of the order. Only
    /// where the bank allows dated changes ("Anzahl terminierte Änderungen"
    /// in `HICDNS` at least 1); otherwise refused before sending.
    #[must_use]
    pub fn effective(mut self, date: Date) -> Self {
        self.effective = Some(date);
        self
    }

    /// The date the change takes effect from, if dated.
    pub fn effective_date(&self) -> Option<Date> {
        self.effective
    }

    /// Gives the change the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The order as the bank listed it.
    pub fn order(&self) -> &StandingOrder {
        &self.order
    }

    /// The new pain.001 document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }

    /// The new schedule.
    pub fn schedule(&self) -> &StandingOrderSchedule {
        &self.schedule
    }
}

impl sealed::Sealed for ModifyStandingOrder {}

impl Operation for ModifyStandingOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ModifyStandingOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCDN` 1 with the whole new document in the schema of the listed
    /// order, its order id, the date of a dated change where `HICDNS`
    /// allows one ("Anzahl terminierte Änderungen" >= 1), and the new
    /// details unless the bank keeps several dated changes, the details
    /// could change and stay as they are [Messages C.10.2.3.2]. Refused
    /// before sending: an order the bank listed without an id (a change,
    /// unlike a deletion, needs it; the bank would answer 9160) and a
    /// change of a schedule part `HICDNS` does not allow.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkcdn>()?;
        let account = self.order.account();
        cx.permitted(account, Hkcdn::ID)?;
        payment::accepted_schema(&self.document, cx, Hkcdn::ID)?;
        payment::single(&self.document, "transactions", Some(payment::Dated::Never))?;
        // The change is sent under the schema the order was listed in, as
        // the bank spells it (compared by message and version).
        // An order known only by its id goes under the new document's.
        let descriptor = match self.order.descriptor() {
            None => self.document.descriptor().clone(),
            Some(listed) if same_message(listed, self.document.descriptor()) => listed.clone(),
            Some(_) => {
                let what = "a schema other than the one the order was listed in";
                return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdn::ID, what }));
            }
        };
        let order_id = order_id(&self.order)?.ok_or(Error::Invalid(EncodeError::Missing { field: "order_id" }))?;
        let parameters = cx.parameters::<HicdnsV1>().map(|hicdns| hicdns.parameters);
        let rules = parameters.as_ref().map(StandingOrderChanges::of);
        if let Some(rules) = &rules {
            changes_allowed(rules, self.order.schedule(), &self.schedule)?;
        }
        let dated = parameters.as_ref().map_or(0, |parameters| parameters.max_scheduled_changes.get());
        if self.effective.is_some() && dated < 1 {
            let what = "a change from a date";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdn::ID, what }));
        }
        if let Some(parameters) = &parameters {
            let allowed = AllowedSchedules {
                monthly_rhythms: &parameters.monthly_rhythms,
                month_days: &parameters.month_days,
                weekly_rhythms: parameters.weekly_rhythms.as_ref(),
                weekdays: parameters.weekdays.as_ref(),
            };
            allowed.check(&self.schedule, Hkcdn::ID)?;
        }
        // [Messages C.10.2.3.2] Dauerauftragdetails: M with at most one
        // dated change, or when the details cannot change, or when they
        // change; N (left out) only when several dated changes are kept,
        // the details could change and stay as they are.
        let changeable = rules.is_some_and(|rules| rules.schedule_changeable());
        let unchanged = dated > 1 && changeable && self.schedule == *self.order.schedule();
        let segment = HkcdnV1 {
            account: kti(account, cx)?,
            descriptor,
            document: payment::document(&self.document)?,
            execution_date: self.effective,
            order_id: Some(order_id),
            details: if unchanged { None } else { Some(details(&self.schedule)?) },
        };
        Ok(Plan::new(Hkcdn::ID).segment(segment))
    }

    /// `HICDN`: the order id, which a bank may change with the order.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let order_id = answer.responses::<HicdnV1>()?.into_iter().next().map(|hicdn| hicdn.order_id);
        Ok(payment::receipt(answer, order_id.as_ref()))
    }
}

/// Refuses a change of a schedule part `HICDNS` does not allow ("…
/// änderbar" N) before sending [Messages C.10.2.3.2].
fn changes_allowed(
    rules: &StandingOrderChanges,
    listed: &StandingOrderSchedule,
    new: &StandingOrderSchedule,
) -> Result<(), Error> {
    let parts = [
        (listed.first() != new.first() && !rules.first_date, "changing the first execution date"),
        (listed.unit() != new.unit() && !rules.unit, "changing the time unit"),
        (listed.every() != new.every() && !rules.rhythm, "changing the rhythm"),
        (listed.day() != new.day() && !rules.day, "changing the execution day"),
        (listed.last() != new.last() && !rules.last_date, "changing the last execution date"),
    ];
    match parts.into_iter().find(|(forbidden, _)| *forbidden) {
        Some((_, what)) => Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdn::ID, what })),
        None => Ok(()),
    }
}

/// "Auftragsidentifikation" of a listed order: sent where the bank
/// assigned one [Messages C.10.2.3.2, C.10.2.3.6].
pub(super) fn order_id(order: &StandingOrder) -> Result<Option<OrderId>, Error> {
    order
        .order_id()
        .map(|id| OrderId::new(id.as_str()))
        .transpose()
        .map_err(|_| Error::Invalid(EncodeError::Invalid { field: "order_id" }))
}
