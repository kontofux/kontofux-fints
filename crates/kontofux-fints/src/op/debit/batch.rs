//! A batch of SEPA direct debits: `HKDME` [Messages C.10.3.2.2.1,
//! C.10.3.2.2.2], B2B `HKBME` [Messages C.10.3.3.2.1, C.10.3.3.2.2].

use super::{DebitScheme, same_scheme};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::OrderReceipt;
use crate::op::address::kti;
use crate::op::batch::stated_total;
use crate::op::payment;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::state::SepaOrder;
use crate::types::{AccountRef, Amount, OrderRef};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::debit::batch::{
    HibmeV1, HibmeV2, HibmesV1, HibmesV2, HidmeV1, HidmeV2, HidmesV1, HidmesV2, Hkbme, HkbmeV1, HkbmeV2, Hkdme,
    HkdmeV1, HkdmeV2,
};

/// Submits several SEPA direct debits as one batch, all collected on the
/// date in the pain.008 document (`HKDME`, or `HKBME` for B2B).
///
/// The sum of the batch goes into the order where the bank requires it
/// ("Summenfeld benötigt"): the stated [`Self::total`], or the document's
/// own sum ([`SepaDocument::control_sum`]); a stated total that differs
/// from the document's sum is refused before sending, because the bank
/// rejects the whole batch for it [Messages C.10.3].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchDirectDebit {
    account: AccountRef,
    document: SepaDocument,
    scheme: DebitScheme,
    total: Option<Amount>,
    single_bookings: bool,
    reference: Option<OrderRef>,
}

impl BatchDirectDebit {
    /// A batch of SEPA core direct debits for `account` as described by
    /// `document`.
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
    /// # let debit = fixtures::debit_document(1250, "FEE-2026-12");
    /// use kontofux_fints::op::BatchDirectDebit;
    ///
    /// let step = access.execute(&credentials, BatchDirectDebit::new(account, debit))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument) -> Self {
        Self {
            account: account.into(),
            document,
            scheme: DebitScheme::Core,
            total: None,
            single_bookings: false,
            reference: None,
        }
    }

    /// Submits the batch as SEPA business-to-business direct debits
    /// (`HKBME`).
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.scheme = DebitScheme::B2b;
        self
    }

    /// States the sum of the batch ("Summenfeld").
    #[must_use]
    pub fn total(mut self, total: Amount) -> Self {
        self.total = Some(total);
        self
    }

    /// Asks the bank to credit every debit separately, where the bank allows
    /// the choice ("Einzelbuchung gewünscht"); refused before sending where
    /// it does not.
    #[must_use]
    pub fn single_bookings(mut self) -> Self {
        self.single_bookings = true;
        self
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The creditor's account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The pain.008 document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }

    /// The scheme.
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The stated sum, if any.
    pub fn stated_total(&self) -> Option<Amount> {
        self.total
    }

    /// Whether separate bookings are requested.
    pub fn wants_single_bookings(&self) -> bool {
        self.single_bookings
    }
}

impl sealed::Sealed for BatchDirectDebit {}

impl Operation for BatchDirectDebit {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::BatchDirectDebit;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKDME` or `HKBME` in the highest version the bank offers, with the
    /// sum where the bank requires it and "Einzelbuchung gewünscht" only
    /// where the bank allows the choice and the application asked for it.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let (version, segment) = match self.scheme {
            DebitScheme::Core => (cx.version::<Hkdme>()?, Hkdme::ID),
            DebitScheme::B2b => (cx.version::<Hkbme>()?, Hkbme::ID),
        };
        cx.permitted(&self.account, segment)?;
        let parameters = BatchParameters::of(self.scheme, version, cx);
        let order = SepaOrder::DebitBatch(self.scheme);
        let descriptor = payment::order_schema(&self.document, cx, order, version, segment)?;
        same_scheme(&self.document, self.scheme)?;
        let single_booking = payment::single_booking(self.single_bookings, parameters.single_allowed, segment)?;
        let control_sum = stated_total(self.total, &self.document, parameters.sum_required)?;
        let account = kti(&self.account, cx)?;
        let document = payment::document(&self.document)?;
        let plan = Plan::new(segment);
        let plan = match (self.scheme, version) {
            (DebitScheme::Core, 1) => {
                plan.segment(HkdmeV1 { account, control_sum, single_booking, descriptor, document })
            }
            (DebitScheme::Core, _) => {
                plan.segment(HkdmeV2 { account, control_sum, single_booking, descriptor, document })
            }
            (DebitScheme::B2b, 1) => {
                plan.segment(HkbmeV1 { account, control_sum, single_booking, descriptor, document })
            }
            (DebitScheme::B2b, _) => {
                plan.segment(HkbmeV2 { account, control_sum, single_booking, descriptor, document })
            }
        };
        Ok(plan)
    }

    /// `HIDME`/`HIBME`: the order id, if the bank gives one at once; the
    /// processing reference of 3070 otherwise.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let mut found: Vec<Option<OrderId>> = Vec::new();
        found.extend(answer.responses::<HidmeV2>()?.into_iter().map(|hidme| hidme.order_id));
        found.extend(answer.responses::<HidmeV1>()?.into_iter().map(|hidme| hidme.order_id));
        found.extend(answer.responses::<HibmeV2>()?.into_iter().map(|hibme| hibme.order_id));
        found.extend(answer.responses::<HibmeV1>()?.into_iter().map(|hibme| hibme.order_id));
        Ok(super::receipt(answer, found.into_iter().flatten().next()))
    }
}

/// What the parameters of a batch transaction say about an order
/// [Messages D "Parameter SEPA-Sammellastschrift einreichen"]: whether the
/// sum is required ("Summenfeld benötigt"), whether single bookings may be
/// asked for ("Einzelbuchung erlaubt"), and the schemas of the transaction
/// (version 2; none means those of `HISPAS`). A bank that sends no
/// parameters requires nothing and allows nothing.
#[derive(Default)]
struct BatchParameters {
    sum_required: bool,
    single_allowed: bool,
}

impl BatchParameters {
    fn of(scheme: DebitScheme, version: u16, cx: &PlanCx<'_>) -> Self {
        let parameters = |sum_required, single_allowed| Self { sum_required, single_allowed };
        let found = match (scheme, version) {
            (DebitScheme::Core, 1) => cx
                .parameters::<HidmesV1>()
                .map(|hidmes| hidmes.parameters)
                .map(|p| parameters(p.control_sum_required, p.single_booking_allowed)),
            (DebitScheme::Core, _) => cx
                .parameters::<HidmesV2>()
                .map(|hidmes| hidmes.parameters)
                .map(|p| parameters(p.control_sum_required, p.single_booking_allowed)),
            (DebitScheme::B2b, 1) => cx
                .parameters::<HibmesV1>()
                .map(|hibmes| hibmes.parameters)
                .map(|p| parameters(p.control_sum_required, p.single_booking_allowed)),
            (DebitScheme::B2b, _) => cx
                .parameters::<HibmesV2>()
                .map(|hibmes| hibmes.parameters)
                .map(|p| parameters(p.control_sum_required, p.single_booking_allowed)),
        };
        found.unwrap_or_default()
    }
}
