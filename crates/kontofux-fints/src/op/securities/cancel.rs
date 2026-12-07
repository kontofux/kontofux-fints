//! The cancellation of a securities order: `HKWPS` [Messages C.4.1.4].

use super::convert::{self, Common};
use super::{InformationRef, SecuritiesOrderReceipt, SecuritiesOrderRef};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::sealed;
use crate::types::{AccountRef, OrderRef};
use crate::v3::segment::Family;
use crate::v3::segment::business::securities::cancel::{HiwpsV3, HiwpssV3, Hkwps, HkwpsV3};

/// Cancels a securities order (`HKWPS`), as far as it was not executed in
/// the meantime ("nur unter dem Vorbehalt der zwischenzeitlichen
/// Ausführung möglich" [Messages C.4.1.4]): the receipt's state does not
/// say that the order is cancelled; a later [`super::SecuritiesOrders`]
/// does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelSecuritiesOrder {
    depot: AccountRef,
    order: SecuritiesOrderRef,
    information: Vec<InformationRef>,
    reference: Option<OrderRef>,
}

impl CancelSecuritiesOrder {
    /// Cancels `order` in `depot`.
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
    /// use kontofux_fints::op::{CancelSecuritiesOrder, SecuritiesOrderRef};
    /// use kontofux_fints::types::OrderId;
    ///
    /// let order = SecuritiesOrderRef::by_id(OrderId::new("WP-0001")?);
    /// let step = access.execute(&credentials, CancelSecuritiesOrder::new(account, order))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(depot: impl Into<AccountRef>, order: SecuritiesOrderRef) -> Self {
        Self { depot: depot.into(), order, information: Vec::new(), reference: None }
    }

    /// The important information the user has read and confirmed, as for
    /// an order ([`super::SecuritiesOrder::acknowledging`]).
    #[must_use]
    pub fn acknowledging(mut self, information: impl IntoIterator<Item = InformationRef>) -> Self {
        self.information = information.into_iter().collect();
        self
    }

    /// The application's own reference of the cancellation ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The depot.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// The order to cancel.
    pub fn order(&self) -> &SecuritiesOrderRef {
        &self.order
    }
}

impl sealed::Sealed for CancelSecuritiesOrder {}

impl Operation for CancelSecuritiesOrder {
    type Output = SecuritiesOrderReceipt;
    const KIND: OperationKind = OperationKind::CancelSecuritiesOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKWPS` 3, submitted as an order, with the depot (always: it is
    /// mandatory where "Depot erforderlich" is `J` and allowed otherwise),
    /// the order's identifiers and the acknowledged information where the
    /// BPD make it mandatory. Refused before sending if the bank does not
    /// offer the transaction or the UPD do not permit it for the depot.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkwps>()?;
        cx.permitted(&self.depot, Hkwps::ID)?;
        let mandatory = cx.parameters::<HiwpssV3>().is_some_and(|hiwpss| hiwpss.parameters.information_mandatory);
        let (order_id, order_number) = convert::identifiers(&self.order)?;
        Ok(Plan::new(Hkwps::ID).segment(HkwpsV3 {
            depot: Some(convert::depot_element(&self.depot, cx)?),
            order_id,
            order_number,
            information: convert::mandatory_references(&self.information, mandatory)?,
        }))
    }

    /// The receipt of `HIWPS`; a bank that answers with return codes only
    /// gives a receipt without identifiers.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<SecuritiesOrderReceipt, Error> {
        let mut answers = answer.responses::<HiwpsV3>()?.into_iter();
        let Some(first) = answers.next() else {
            return Ok(Common::empty().receipt(answer));
        };
        let mut important = first.important_information;
        important.extend(answers.flat_map(|hiwps| hiwps.important_information));
        let common = Common {
            resend_required: first.resend_required,
            order_id: first.order_id,
            order_number: first.order_number,
            status: first.status,
            information: first.information.map(|text| text.as_str().to_owned()),
            important_information: important,
        };
        Ok(common.receipt(answer))
    }
}
