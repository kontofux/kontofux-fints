//! Changing a pending single direct debit the bank listed: `HKDSA`, B2B
//! `HKBSA` [Messages C.10.2.5.4.4, C.10.2.6.2.3].

use super::{DebitScheme, ScheduledDebit, order_id};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::OrderReceipt;
use crate::op::address::kti;
use crate::op::payment;
use crate::payload::{PayloadFormat, SepaDocument};
use crate::sealed;
use crate::types::OrderRef;
use crate::v3::segment::Family;
use crate::v3::segment::business::debit::modify::{HibsaV1, HidsaV1, Hkbsa, HkbsaV1, Hkdsa, HkdsaV1};

/// Replaces a pending single direct debit the bank listed by `document`
/// (`HKDSA`, or `HKBSA` for B2B): "Die Felder sind so zu belegen, wie die
/// terminierte SEPA- … Einzellastschrift nach der Änderung ausgeführt
/// werden soll".
///
/// The new document must use the schema of the listing ("zwingend das
/// gleiche pain message-Schema" [Messages C.10.2.5.4.4]), and the debit
/// needs an order id; both are checked before sending. The receipt names
/// the debit's order id, a new one if the bank gave one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifyDirectDebit {
    debit: ScheduledDebit,
    document: SepaDocument,
    reference: Option<OrderRef>,
}

impl ModifyDirectDebit {
    /// Changes `debit`, as the bank listed it, to `document`.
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
    /// # let debit = fixtures::debit_document(1250, "FEE-2026-12");
    /// use kontofux_fints::op::{ModifyDirectDebit, ScheduledDebits};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, ScheduledDebits::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, ModifyDirectDebit::new(item, debit.clone()))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(debit: &ScheduledDebit, document: SepaDocument) -> Self {
        Self { debit: debit.clone(), document, reference: None }
    }

    /// Gives the change the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The debit as the bank listed it.
    pub fn debit(&self) -> &ScheduledDebit {
        &self.debit
    }

    /// The new document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }
}

impl sealed::Sealed for ModifyDirectDebit {}

impl Operation for ModifyDirectDebit {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ModifyDirectDebit;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKDSA` or `HKBSA` (by the scheme of the listing) with the listed
    /// account, the new document under the listed descriptor and the order
    /// id; an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let segment = match self.debit.scheme() {
            DebitScheme::Core => cx.version::<Hkdsa>().map(|_| Hkdsa::ID)?,
            DebitScheme::B2b => cx.version::<Hkbsa>().map(|_| Hkbsa::ID)?,
        };
        let account = self.debit.account();
        cx.permitted(account, segment)?;
        let listed = match self.debit.document().format() {
            PayloadFormat::Sepa(descriptor) => Some(descriptor),
            _ => None,
        };
        if listed != Some(self.document.descriptor()) {
            let what = "a schema other than the one the debit was listed in";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment, what }));
        }
        // The whole new debit: one, of the listed scheme, as a new single
        // debit [Messages C.10.2.5.4.4].
        super::same_scheme(&self.document, self.debit.scheme())?;
        payment::single(&self.document, "debits", None)?;
        let order_id = order_id(self.debit.order_id())?;
        let (account, descriptor) = (kti(account, cx)?, self.document.descriptor().clone());
        let document = payment::document(&self.document)?;
        let plan = Plan::new(segment).acting_on(order_id.as_str());
        let plan = match self.debit.scheme() {
            DebitScheme::Core => plan.segment(HkdsaV1 { account, descriptor, document, order_id }),
            DebitScheme::B2b => plan.segment(HkbsaV1 { account, descriptor, document, order_id }),
        };
        Ok(plan)
    }

    /// `HIDSA`/`HIBSA`: the order id of the changed debit, which may be a
    /// new one; the debit's own id where the bank answers without it.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let mut found = Vec::new();
        found.extend(answer.responses::<HidsaV1>()?.into_iter().map(|hidsa| hidsa.order_id));
        found.extend(answer.responses::<HibsaV1>()?.into_iter().map(|hibsa| hibsa.order_id));
        Ok(super::receipt(answer, found.into_iter().next()))
    }
}
