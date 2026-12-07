//! A single SEPA credit transfer (`HKCCS`) [Messages C.10.2.1] or SEPA
//! instant payment (`HKIPZ`) [Messages C.10.2.9.1].

use super::address::kti;
use super::instant::payment_status;
use super::payment::{self, Dated, accepted_schema, conversion, conversion_not_allowed, order_schema};
use super::receipt::OrderReceipt;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::state::SepaOrder;
use crate::types::{AccountRef, OrderRef};
use crate::v3::segment::Family;
use crate::v3::segment::business::instant::{HiipzV1, HiipzV2, HiipzsV2, Hkipz, HkipzV1, HkipzV2};
use crate::v3::segment::business::transfer::{Hkccs, HkccsV1};

/// Submits a single SEPA credit transfer (`HKCCS`), or a SEPA instant
/// payment (`HKIPZ`).
///
/// The pain.001 document comes from the application or a companion crate;
/// its descriptor must be one the bank accepts
/// ([`crate::state::BankParameters::sepa_descriptors`]). Where the bank
/// requires a Verification of Payee, the engine requests it with the order
/// and surfaces the result as a challenge or in the receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditTransfer {
    account: AccountRef,
    document: SepaDocument,
    instant: bool,
    conversion: bool,
    reference: Option<OrderRef>,
}

impl CreditTransfer {
    /// A transfer from `account` (`&Account` or [`AccountRef`]) as described
    /// by `document`.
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
    /// use kontofux_fints::op::CreditTransfer;
    ///
    /// let step = access.execute(&credentials, CreditTransfer::new(account, document))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument) -> Self {
        Self { account: account.into(), document, instant: false, conversion: false, reference: None }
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

    /// Submits the transfer as an instant payment.
    ///
    /// The receipt may say that the payment is not final yet (return code
    /// 3045): ask with [`InstantStatus`](super::InstantStatus) under the
    /// receipt's order id [Messages C.10.2.9.1].
    #[must_use]
    pub fn instant(mut self) -> Self {
        self.instant = true;
        self
    }

    /// Submits the transfer as an instant payment that the bank may execute
    /// as a standard credit transfer if it cannot be an instant one, for
    /// example because the payee's bank does not take instant payments
    /// ("Umwandlung nach SEPA-Überweisung zulässig", `HKIPZ` version 2
    /// [Messages C.10.2.9.1.2]). Implies [`Self::instant`].
    ///
    /// Only where the bank allows it in its parameter data; otherwise
    /// refused before sending. A converted payment is reported with return
    /// code 3270 in the receipt's feedback, and then the instant status
    /// query cannot tell whether it arrived: the user checks the account.
    #[must_use]
    pub fn allow_conversion(mut self) -> Self {
        self.instant = true;
        self.conversion = true;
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

    /// Whether the transfer is submitted as an instant payment.
    pub fn is_instant(&self) -> bool {
        self.instant
    }

    /// Whether the bank may execute the instant payment as a standard
    /// credit transfer instead.
    pub fn conversion_allowed(&self) -> bool {
        self.conversion
    }

    /// `HKIPZ` in the version the bank offers [Messages C.10.2.9.1]: the
    /// schema one of `HIIPZS` or, if it lists none, of `HISPAS`; in version
    /// 2 "Umwandlung nach SEPA-Überweisung zulässig" exactly where `HIIPZS`
    /// allows it.
    fn instant_plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkipz>()?;
        cx.permitted(&self.account, Hkipz::ID)?;
        payment::single(&self.document, "transactions", Some(Dated::Never))?;
        let account = kti(&self.account, cx)?;
        let document = payment::document(&self.document)?;
        let descriptor = order_schema(&self.document, cx, SepaOrder::InstantTransfer, version, Hkipz::ID)?;
        let plan = Plan::new(Hkipz::ID);
        let plan = match version {
            1 => {
                if self.conversion {
                    return Err(conversion_not_allowed(Hkipz::ID));
                }
                plan.segment(HkipzV1 { account, descriptor, document })
            }
            _ => {
                let parameters = cx.parameters::<HiipzsV2>().map(|hiipzs| hiipzs.parameters);
                let allowed = parameters.is_some_and(|parameters| parameters.conversion_allowed);
                let allow_conversion = conversion(self.conversion, allowed, Hkipz::ID)?;
                plan.segment(HkipzV2 { account, descriptor, document, allow_conversion })
            }
        };
        Ok(plan)
    }
}

impl sealed::Sealed for CreditTransfer {}

impl Operation for CreditTransfer {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::CreditTransfer;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCCS` 1 with the ordering account, the document's descriptor and
    /// the document unchanged [Messages C.10.2.1], or `HKIPZ` for an
    /// instant payment, submitted as an order: a bank that exempts it from
    /// strong customer authentication executes it on arrival. Refused
    /// before sending if the bank does not offer the transaction, the UPD
    /// do not permit it for the account, or the document's schema is not a
    /// credit transfer schema the bank lists.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        if self.instant {
            return self.instant_plan(cx);
        }
        cx.version::<Hkccs>()?;
        cx.permitted(&self.account, Hkccs::ID)?;
        payment::single(&self.document, "transactions", Some(Dated::Never))?;
        let descriptor = accepted_schema(&self.document, cx, Hkccs::ID)?;
        let segment =
            HkccsV1 { account: kti(&self.account, cx)?, descriptor, document: payment::document(&self.document)? };
        Ok(Plan::new(Hkccs::ID).segment(segment))
    }

    /// `HKCCS` is answered without a data segment [Messages C.10.2.1]: the
    /// receipt names the processing reference of return code 3070, if the
    /// bank gave one. `HIIPZ` names the order id for the status query and
    /// the state of the instant payment [Messages C.10.2.9.1].
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let v2 = answer.responses::<HiipzV2>()?.into_iter().next().map(|hiipz| (hiipz.order_id, hiipz.status));
        let instant = match v2 {
            Some(found) => Some(found),
            None => answer.responses::<HiipzV1>()?.into_iter().next().map(|hiipz| (hiipz.order_id, hiipz.status)),
        };
        Ok(match instant {
            Some((order_id, status)) => {
                payment::receipt(answer, Some(&order_id)).with_status(status.map(payment_status))
            }
            None => payment::receipt(answer, None),
        })
    }
}
