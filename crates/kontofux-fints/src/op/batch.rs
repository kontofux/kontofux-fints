//! A SEPA batch transfer (`HKCCM`) [Messages C.10.3.1.1] or SEPA instant
//! payment batch (`HKIPM`) [Messages C.10.3.5.1].

use super::address::kti;
use super::payment::{self, accepted_schema, btg, conversion, conversion_not_allowed, order_schema};
use super::receipt::OrderReceipt;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::state::SepaOrder;
use crate::types::{AccountRef, Amount, OrderRef};
use crate::v3::segment::business::batch::{HiccmsV1, Hkccm, HkccmV1};
use crate::v3::segment::business::instant::{HiipmV1, HiipmV2, HiipmsV1, HiipmsV2, Hkipm, HkipmV1, HkipmV2};
use crate::v3::segment::business::vop::HkvooV1;
use crate::v3::segment::group::Btg;
use crate::v3::segment::{EncodeError, Family, Segment};

/// Submits several SEPA credit transfers as one batch (`HKCCM`), or as a
/// batch of instant payments (`HKIPM`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchTransfer {
    account: AccountRef,
    document: SepaDocument,
    total: Option<Amount>,
    single_bookings: bool,
    instant: bool,
    conversion: bool,
    waive_payee_verification: bool,
    reference: Option<OrderRef>,
}

impl BatchTransfer {
    /// A batch from `account` as described by `document`.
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
    /// use kontofux_fints::op::BatchTransfer;
    ///
    /// let step = access.execute(&credentials, BatchTransfer::new(account, document))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument) -> Self {
        Self {
            account: account.into(),
            document,
            total: None,
            single_bookings: false,
            instant: false,
            conversion: false,
            waive_payee_verification: false,
            reference: None,
        }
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

    /// States the sum of the batch, which some banks require as a check.
    #[must_use]
    pub fn total(mut self, total: Amount) -> Self {
        self.total = Some(total);
        self
    }

    /// Asks the bank to book every transfer of the batch separately, where
    /// the bank allows the choice.
    #[must_use]
    pub fn single_bookings(mut self) -> Self {
        self.single_bookings = true;
        self
    }

    /// Submits the batch as instant payments (`HKIPM`)
    /// [Messages C.10.3.5.1].
    #[must_use]
    pub fn instant(mut self) -> Self {
        self.instant = true;
        self
    }

    /// Submits the batch as instant payments that the bank may execute as
    /// standard credit transfers where they cannot be instant ones
    /// ("Umwandlung nach SEPA-Überweisung zulässig" of `HKIPM`). Implies
    /// [`Self::instant`]; only where the bank allows it, otherwise refused
    /// before sending.
    #[must_use]
    pub fn allow_conversion(mut self) -> Self {
        self.instant = true;
        self.conversion = true;
        self
    }

    /// Waives the Verification of Payee for this batch ("Opt-Out", `HKVOO`
    /// sent with the order [VOP C.10.7.2]): the payees' names are not
    /// checked.
    ///
    /// For non-consumers only: the bank offers it per account in the user
    /// parameter data and per transaction in `HIVOOS`; where it does not,
    /// the order is refused before sending. A batch of a single transfer
    /// cannot waive the check (the bank declines it). The bank answers with
    /// a notice about the consequences ("Aufklärungstext Opt-Out", in a
    /// [`PayeeCheck`](crate::sca::PayeeCheck) with status
    /// [`Waived`](crate::sca::PayeeStatus::Waived)) that must be shown to
    /// the user before the batch is authorised.
    #[must_use]
    pub fn without_payee_verification(mut self) -> Self {
        self.waive_payee_verification = true;
        self
    }

    /// Whether the batch is submitted as instant payments.
    pub fn is_instant(&self) -> bool {
        self.instant
    }

    /// Whether the bank may execute the instant payments as standard
    /// credit transfers instead.
    pub fn conversion_allowed(&self) -> bool {
        self.conversion
    }

    /// Whether the Verification of Payee is waived.
    pub fn waives_payee_verification(&self) -> bool {
        self.waive_payee_verification
    }

    /// The account to debit.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The pain.001 document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }

    /// The stated sum of the batch, if any.
    pub fn stated_total(&self) -> Option<Amount> {
        self.total
    }

    /// Whether separate bookings are requested.
    pub fn wants_single_bookings(&self) -> bool {
        self.single_bookings
    }
}

impl sealed::Sealed for BatchTransfer {}

impl Operation for BatchTransfer {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::BatchTransfer;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCCM` [Messages C.10.3.1.1] or `HKIPM` [Messages C.10.3.5.1],
    /// with the sum where the bank requires it, "Einzelbuchung gewünscht"
    /// only where the bank allows the choice and the application asked for
    /// it, and `HKVOO` where the batch waives the Verification of Payee
    /// and the UPD permit that for the account [VOP C.10.7.2].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let plan = if self.instant { self.instant_plan(cx)? } else { self.batch_plan(cx)? };
        if !self.waive_payee_verification {
            return Ok(plan);
        }
        cx.permitted(&self.account, HkvooV1::ID)?;
        Ok(plan.without_payee_check())
    }

    /// `HKCCM` has no response segment, `HIIPM` names the order id
    /// [Messages C.10.3.1.1, C.10.3.5.1].
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let v2 = answer.responses::<HiipmV2>()?.into_iter().next().map(|hiipm| hiipm.order_id);
        let order_id = match v2 {
            Some(order_id) => Some(order_id),
            None => answer.responses::<HiipmV1>()?.into_iter().next().map(|hiipm| hiipm.order_id),
        };
        Ok(payment::receipt(answer, order_id.as_ref()))
    }
}

impl BatchTransfer {
    /// `HKCCM` 1 [Messages C.10.3.1.1].
    fn batch_plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkccm>()?;
        cx.permitted(&self.account, Hkccm::ID)?;
        let descriptor = accepted_schema(&self.document, cx, Hkccm::ID)?;
        let parameters = cx.parameters::<HiccmsV1>().map(|hiccms| hiccms.parameters);
        let required = parameters.as_ref().is_some_and(|parameters| parameters.control_sum_required);
        let single_allowed = parameters.as_ref().is_some_and(|parameters| parameters.single_booking_allowed);
        let single_booking = payment::single_booking(self.single_bookings, single_allowed, Hkccm::ID)?;
        let segment = HkccmV1 {
            account: kti(&self.account, cx)?,
            control_sum: self.control_sum(required)?,
            single_booking,
            descriptor,
            document: payment::document(&self.document)?,
        };
        Ok(Plan::new(Hkccm::ID).segment(segment))
    }

    /// `HKIPM` in the version the bank offers [Messages C.10.3.5.1].
    fn instant_plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkipm>()?;
        cx.permitted(&self.account, Hkipm::ID)?;
        let account = kti(&self.account, cx)?;
        let document = payment::document(&self.document)?;
        let descriptor = order_schema(&self.document, cx, SepaOrder::InstantBatch, version, Hkipm::ID)?;
        let plan = Plan::new(Hkipm::ID);
        let plan = match version {
            1 => {
                let parameters = cx.parameters::<HiipmsV1>().map(|hiipms| hiipms.parameters);
                if self.conversion {
                    return Err(conversion_not_allowed(Hkipm::ID));
                }
                let control_sum =
                    self.control_sum(parameters.is_some_and(|parameters| parameters.control_sum_required))?;
                plan.segment(HkipmV1 { account, control_sum, descriptor, document })
            }
            _ => {
                let parameters = cx.parameters::<HiipmsV2>().map(|hiipms| hiipms.parameters);
                let required = parameters.as_ref().is_some_and(|parameters| parameters.control_sum_required);
                let allowed = parameters.as_ref().is_some_and(|parameters| parameters.conversion_allowed);
                let allow_conversion = conversion(self.conversion, allowed, Hkipm::ID)?;
                let control_sum = self.control_sum(required)?;
                plan.segment(HkipmV2 { account, control_sum, descriptor, document, allow_conversion })
            }
        };
        Ok(plan)
    }

    /// "Summenfeld": mandatory where the bank requires it ("Summenfeld
    /// benötigt" = J), optional otherwise [Messages C.10.3.1.1].
    fn control_sum(&self, required: bool) -> Result<Option<Btg>, Error> {
        stated_total(self.total, &self.document, required)
    }
}

/// The "Summenfeld" of a batch order over `document` (credit transfers now,
/// direct debits alike), checked before anything is sent: the stated
/// `total`, or where the bank requires one and none was stated, the sum the
/// document's writer gave ([`SepaDocument::control_sum`]).
///
/// A total is the sum of amounts of at least 0.01 in whole cents [DK
/// Anlage 3 2.2.1, `ActiveOrHistoricCurrencyAndAmount`]: zero, a negative
/// value or a fraction of a cent is [`EncodeError::Invalid`]; one that
/// differs from the document's own sum, in value or currency, is
/// [`EncodeError::Inconsistent`]; one too long for `wrt` is refused when the
/// segment is written [Formals B.4.1].
pub(crate) fn stated_total(
    total: Option<Amount>,
    document: &SepaDocument,
    required: bool,
) -> Result<Option<Btg>, Error> {
    let invalid = || Error::Invalid(EncodeError::Invalid { field: "total" });
    let Some(total) = total.or(document.control_sum().filter(|_| required)) else {
        return match required {
            true => Err(Error::Invalid(EncodeError::Missing { field: "total" })),
            false => Ok(None),
        };
    };
    let stated = cents(total).filter(|stated| *stated > 0).ok_or_else(invalid)?;
    if let Some(sum) = document.control_sum() {
        if cents(sum) != Some(stated) || sum.currency != total.currency {
            return Err(Error::Invalid(EncodeError::Inconsistent { field: "total" }));
        }
    }
    Ok(Some(btg(total)))
}

/// `amount` in whole cents; `None` for a fraction of a cent or a value
/// beyond `i64`.
fn cents(amount: Amount) -> Option<i64> {
    let (mantissa, scale) = (amount.value.mantissa(), u32::from(amount.value.scale()));
    match scale.checked_sub(2) {
        None => mantissa.checked_mul(10_i64.checked_pow(2u32.checked_sub(scale)?)?),
        Some(extra) => {
            let divisor = 10_i64.checked_pow(extra)?;
            if mantissa.checked_rem(divisor)? == 0 { mantissa.checked_div(divisor) } else { None }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Currency, Decimal, SepaDescriptor};

    fn euro(mantissa: i64, scale: u8) -> Amount {
        Amount { value: Decimal::new(mantissa, scale).unwrap(), currency: Currency::EUR }
    }

    fn document(sum: Option<Amount>) -> SepaDocument {
        let descriptor = SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09").unwrap();
        let document = SepaDocument::new(descriptor, b"<Document/>".to_vec());
        match sum {
            Some(sum) => document.with_control_sum(sum),
            None => document,
        }
    }

    #[test]
    fn amounts_count_in_whole_cents() {
        assert_eq!(cents(euro(1250, 2)), Some(1250));
        assert_eq!(cents(euro(125, 1)), Some(1250));
        assert_eq!(cents(euro(12, 0)), Some(1200));
        assert_eq!(cents(euro(12_500, 3)), Some(1250));
        assert_eq!(cents(euro(12_501, 3)), None, "a fraction of a cent");
        assert_eq!(cents(euro(i64::MAX, 0)), None, "beyond i64 in cents");
    }

    #[test]
    fn a_bank_that_requires_a_total_gets_the_documents_own_sum() {
        // [Messages C.10.3.1.1] "Summenfeld benötigt" J.
        let stated = stated_total(None, &document(Some(euro(1250, 2))), true).unwrap();
        assert_eq!(stated.map(|btg| btg.value), Some(euro(1250, 2).value));
        assert_eq!(stated_total(None, &document(Some(euro(1250, 2))), false).unwrap(), None);
        let missing = stated_total(None, &document(None), true);
        assert!(matches!(missing, Err(Error::Invalid(EncodeError::Missing { field: "total" }))));
    }

    #[test]
    fn a_total_in_another_currency_than_the_document_is_inconsistent() {
        let other = Amount { value: Decimal::new(1250, 2).unwrap(), currency: Currency::new("CHF").unwrap() };
        let result = stated_total(Some(other), &document(Some(euro(1250, 2))), false);
        assert!(matches!(result, Err(Error::Invalid(EncodeError::Inconsistent { field: "total" }))));
    }
}
