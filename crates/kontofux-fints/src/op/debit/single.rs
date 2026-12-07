//! A single SEPA direct debit: `HKDSE` [Messages C.10.2.5.4.1,
//! C.10.2.5.4.2], B2B `HKBSE` [Messages C.10.2.6.2.1, C.10.2.6.2.2].

use super::{DebitScheme, same_scheme};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::OrderReceipt;
use crate::op::address::kti;
use crate::op::payment;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::state::SepaOrder;
use crate::types::{AccountRef, OrderRef};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::debit::single::{
    HibseV1, HibseV2, HidseV1, HidseV2, Hkbse, HkbseV1, HkbseV2, Hkdse, HkdseV1, HkdseV2,
};

/// Submits a single SEPA direct debit, to be collected on the date in its
/// pain.008 document (`HKDSE`, or `HKBSE` for B2B).
///
/// The document holds exactly one debit ([Messages C.10.2.5]) of the
/// order's scheme (local instrument `CORE`, or `B2B` for [`DirectDebit::b2b`]
/// [Messages C.10.2.5.4.1, C.10.2.6.2.1]): both are checked before sending
/// where the document's writer stated them
/// ([`SepaDocument::transactions`], [`SepaDocument::debit_scheme`], set by
/// `kontofux_fints_formats::bridge`). Its schema must be a "SEPA Lastschrift
/// Kunde-Bank" schema the bank accepts (in `HISPAS`, or in the
/// transaction's parameters, version 2), and the account is the creditor's
/// (`<CdtrAcct>`). Whether the date lies within
/// the bank's lead times is the bank's check (return code 9210).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectDebit {
    account: AccountRef,
    document: SepaDocument,
    scheme: DebitScheme,
    reference: Option<OrderRef>,
}

impl DirectDebit {
    /// A SEPA core direct debit for `account` as described by `document`.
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
    /// use kontofux_fints::op::DirectDebit;
    ///
    /// let step = access.execute(&credentials, DirectDebit::new(account, debit))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument) -> Self {
        Self { account: account.into(), document, scheme: DebitScheme::Core, reference: None }
    }

    /// Submits the debit as a SEPA business-to-business direct debit
    /// (`HKBSE`); the document must carry the local instrument `B2B`.
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.scheme = DebitScheme::B2b;
        self
    }

    /// Gives the order the application's own reference ([`OrderRef`]):
    /// never sent to the bank, but carried on the request, in every
    /// challenge and in a driver's stored record.
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The creditor's account, to be credited.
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
}

impl sealed::Sealed for DirectDebit {}

impl Operation for DirectDebit {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::DirectDebit;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKDSE` or `HKBSE` in the highest version the bank offers, with the
    /// creditor's account, the document's descriptor and the document
    /// unchanged, submitted as an order (with a Verification of Payee only
    /// where the bank lists the segment in `HIVPPS`).
    /// Refused before sending if the bank does not offer the transaction,
    /// the UPD do not permit it for the account, or the document's schema
    /// is not a pain.008 schema the bank accepts for it.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let (version, segment) = match self.scheme {
            DebitScheme::Core => (cx.version::<Hkdse>()?, Hkdse::ID),
            DebitScheme::B2b => (cx.version::<Hkbse>()?, Hkbse::ID),
        };
        cx.permitted(&self.account, segment)?;
        let order = SepaOrder::DirectDebit(self.scheme);
        let descriptor = payment::order_schema(&self.document, cx, order, version, segment)?;
        same_scheme(&self.document, self.scheme)?;
        // One debit [Messages C.10.2.5 "SEPA-Einzellastschriften",
        // C.10.2.6]; several are a batch (`HKDME`, `HKBME`).
        payment::single(&self.document, "debits", None)?;
        let account = kti(&self.account, cx)?;
        let document = payment::document(&self.document)?;
        let plan = Plan::new(segment);
        let plan = match (self.scheme, version) {
            (DebitScheme::Core, 1) => plan.segment(HkdseV1 { account, descriptor, document }),
            (DebitScheme::Core, _) => plan.segment(HkdseV2 { account, descriptor, document }),
            (DebitScheme::B2b, 1) => plan.segment(HkbseV1 { account, descriptor, document }),
            (DebitScheme::B2b, _) => plan.segment(HkbseV2 { account, descriptor, document }),
        };
        Ok(plan)
    }

    /// `HIDSE`/`HIBSE`: the order id, needed to change or cancel the debit,
    /// if the bank gives one at once; the processing reference of 3070
    /// otherwise.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let mut found: Vec<Option<OrderId>> = Vec::new();
        found.extend(answer.responses::<HidseV2>()?.into_iter().map(|hidse| hidse.order_id));
        found.extend(answer.responses::<HidseV1>()?.into_iter().map(|hidse| hidse.order_id));
        found.extend(answer.responses::<HibseV2>()?.into_iter().map(|hibse| hibse.order_id));
        found.extend(answer.responses::<HibseV1>()?.into_iter().map(|hibse| hibse.order_id));
        Ok(super::receipt(answer, found.into_iter().flatten().next()))
    }
}
