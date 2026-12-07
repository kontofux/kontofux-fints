//! Cancelling a pending direct debit the bank listed: a single debit
//! (`HKDSL`, B2B `HKBSL`) [Messages C.10.2.5.4.7, C.10.2.6.2.6] or a batch
//! (`HKDML`, B2B `HKBML`) [Messages C.10.3.2.2.5, C.10.3.3.2.4].

use super::{DebitScheme, ScheduledDebit, ScheduledDebitBatch, order_id};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::OrderReceipt;
use crate::op::address::kti;
use crate::op::payment::btg;
use crate::payload::PayloadFormat;
use crate::sealed;
use crate::types::{OrderRef, SepaDescriptor};
use crate::v3::segment::business::debit::cancel::{
    HibslsV1, HidslsV1, Hkbml, HkbmlV1, Hkbsl, HkbslV1, Hkdml, HkdmlV1, Hkdsl, HkdslV1,
};
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::{EncodeError, Family};

/// Cancels a pending single direct debit as the bank listed it (`HKDSL`, or
/// `HKBSL` for B2B), by its order id, with its document where the bank asks
/// for it ("Senden der Auftragsdaten erforderlich"). A debit the bank
/// listed without an order id cannot be cancelled by FinTS: refused before
/// sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelDirectDebit {
    debit: ScheduledDebit,
    reference: Option<OrderRef>,
}

impl CancelDirectDebit {
    /// Cancels `debit`, as the bank listed it ([`super::ScheduledDebits`]).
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
    /// use kontofux_fints::op::{CancelDirectDebit, ScheduledDebits};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, ScheduledDebits::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, CancelDirectDebit::new(item))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(debit: &ScheduledDebit) -> Self {
        Self { debit: debit.clone(), reference: None }
    }

    /// Gives the cancellation the application's own reference
    /// ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The debit as the bank listed it.
    pub fn debit(&self) -> &ScheduledDebit {
        &self.debit
    }
}

impl sealed::Sealed for CancelDirectDebit {}

impl Operation for CancelDirectDebit {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::CancelDirectDebit;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKDSL` or `HKBSL` (by the scheme of the listing) with the order id,
    /// and with the listed descriptor and document exactly where the bank
    /// requires them; an order. Refused before sending without an order id.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let (segment, required) = match self.debit.scheme() {
            DebitScheme::Core => {
                cx.version::<Hkdsl>()?;
                (Hkdsl::ID, cx.parameters::<HidslsV1>().is_some_and(|p| p.parameters.order_data_required))
            }
            DebitScheme::B2b => {
                cx.version::<Hkbsl>()?;
                (Hkbsl::ID, cx.parameters::<HibslsV1>().is_some_and(|p| p.parameters.order_data_required))
            }
        };
        let account = self.debit.account();
        cx.permitted(account, segment)?;
        let order_id = order_id(self.debit.order_id())?;
        let (descriptor, document) = if required { order_data(&self.debit)? } else { (None, None) };
        let account = kti(account, cx)?;
        let plan = Plan::new(segment).acting_on(order_id.as_str());
        let plan = match self.debit.scheme() {
            DebitScheme::Core => plan.segment(HkdslV1 { account, descriptor, document, order_id }),
            DebitScheme::B2b => plan.segment(HkbslV1 { account, descriptor, document, order_id }),
        };
        Ok(plan)
    }

    /// No data segment answers [Messages C.10.2.5.4.7]: the receipt names
    /// the order id of the cancelled debit.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(super::receipt(answer, None))
    }
}

/// Cancels a pending batch of direct debits as the bank listed it
/// (`HKDML`, or `HKBML` for B2B), with the data of the listing for the
/// bank's checks [Messages C.10.3.2.2.5].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelDebitBatch {
    batch: ScheduledDebitBatch,
    reference: Option<OrderRef>,
}

impl CancelDebitBatch {
    /// Cancels `batch`, as the bank listed it ([`super::DebitBatches`]).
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
    /// use kontofux_fints::op::{CancelDebitBatch, DebitBatches};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, DebitBatches::of(account.clone()))? else { return Ok(()) };
    /// for item in listed.value() {
    ///     let step = access.execute(&credentials, CancelDebitBatch::new(item))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(batch: &ScheduledDebitBatch) -> Self {
        Self { batch: batch.clone(), reference: None }
    }

    /// Gives the cancellation the application's own reference
    /// ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The batch as the bank listed it.
    pub fn batch(&self) -> &ScheduledDebitBatch {
        &self.batch
    }
}

impl sealed::Sealed for CancelDebitBatch {}

impl Operation for CancelDebitBatch {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::CancelDebitBatch;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKDML` or `HKBML` with the order id, the account, the dates, the
    /// count and the sum of the listing; an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let batch = &self.batch;
        let segment = match batch.scheme() {
            DebitScheme::Core => cx.version::<Hkdml>().map(|_| Hkdml::ID)?,
            DebitScheme::B2b => cx.version::<Hkbml>().map(|_| Hkbml::ID)?,
        };
        cx.permitted(batch.account(), segment)?;
        let order_id = order_id(Some(batch.order_id()))?;
        let count =
            Num::new(u64::from(batch.count())).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "count" }))?;
        let (account, submitted, collection, total) =
            (kti(batch.account(), cx)?, batch.submitted(), batch.collection(), btg(batch.total()));
        let plan = Plan::new(segment).acting_on(order_id.as_str());
        let plan = match batch.scheme() {
            DebitScheme::Core => plan.segment(HkdmlV1 { order_id, account, submitted, collection, count, total }),
            DebitScheme::B2b => plan.segment(HkbmlV1 { order_id, account, submitted, collection, count, total }),
        };
        Ok(plan)
    }

    /// No data segment answers [Messages C.10.3.2.2.5]: the receipt names
    /// the batch's order id.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(super::receipt(answer, None))
    }
}

/// "SEPA Descriptor" and "SEPA pain message" of a cancellation where the
/// bank requires them ("Senden der Auftragsdaten erforderlich" = J
/// [Messages C.10.2.5.4.7]): the debit as the bank listed it.
fn order_data(debit: &ScheduledDebit) -> Result<(Option<SepaDescriptor>, Option<Bytes>), Error> {
    let PayloadFormat::Sepa(descriptor) = debit.document().format() else {
        return Err(Error::Invalid(EncodeError::Missing { field: "descriptor" }));
    };
    let document = Bytes::new(debit.document().bytes().to_vec())
        .map_err(|_| Error::Invalid(EncodeError::Invalid { field: "document" }))?;
    Ok((Some(descriptor.clone()), Some(document)))
}
