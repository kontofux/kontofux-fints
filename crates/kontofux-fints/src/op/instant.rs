//! The status of an instant payment (`HKIPS`) [Messages C.10.2.9.2].
//!
//! An instant payment is final within seconds, but the bank's answer to
//! `HKIPZ` may come before that: return code 3045 asks the client to query
//! the status. A client that submits instant payments must offer this query
//! ("Realisierung Kunde: verpflichtend" [Messages C.10.2.9.2]).

use super::address::kti;
use super::payment::transfer_schemas;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, ProtocolError};
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, OrderId};
use crate::v3::segment::business::OrderId as WireOrderId;
use crate::v3::segment::business::instant::{HiipsV1, HiipssV1, Hkips, HkipsV1, SepaOrderStatus};
use crate::v3::segment::business::standing::SupportedPainMessages;
use crate::v3::segment::{EncodeError, Family, Segment};

/// The state of a SEPA order as the bank reports it ("Status SEPA-Auftrag",
/// version 2) [Messages D, "Status SEPA-Auftrag"].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PaymentStatus {
    /// 1: scheduled ("in Terminierung").
    Scheduled,
    /// 2: rejected by the first collecting agent.
    RejectedByFirstAgent,
    /// 3: in process.
    InProcess,
    /// 4: processed on the creditor's side, booking initiated.
    ProcessedByCreditor,
    /// 5: an R-transaction (return) was initiated.
    ReturnInitiated,
    /// 6: the order failed.
    Failed,
    /// 7: executed; the money is available to the payee.
    Executed,
    /// 8: rejected by the payer's payment service provider.
    RejectedByPayerBank,
    /// 9: rejected by the payee's payment service provider.
    RejectedByPayeeBank,
    /// A status code outside the list of the standard: not final; ask
    /// again later.
    Unknown,
}

impl PaymentStatus {
    /// Whether the status is final: the payment arrived or will not.
    pub fn is_final(self) -> bool {
        matches!(
            self,
            Self::RejectedByFirstAgent
                | Self::ReturnInitiated
                | Self::Failed
                | Self::Executed
                | Self::RejectedByPayerBank
                | Self::RejectedByPayeeBank
        )
    }
}

/// Asks for the status of an instant payment submitted before (`HKIPS`),
/// by the order id from its receipt.
///
/// Reading, not an order: it executes nothing and may be repeated. While
/// the payment is not final the bank answers with return code 3045 ("query
/// again"); waiting between queries is the application's business.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstantStatus {
    account: AccountRef,
    order_id: OrderId,
    without_tan: bool,
}

impl InstantStatus {
    /// The status of the instant payment from `account` that the bank
    /// accepted under `order_id`
    /// ([`OrderReceipt::order_id`](super::OrderReceipt::order_id)).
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
    /// use kontofux_fints::op::InstantStatus;
    ///
    /// use kontofux_fints::types::OrderId;
    ///
    /// let order = OrderId::new("IP-0001")?;
    /// let step = access.execute(&credentials, InstantStatus::of(account, &order))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>, order_id: &OrderId) -> Self {
        Self { account: account.into(), order_id: order_id.clone(), without_tan: false }
    }

    /// The request must not make the bank ask the user for a TAN or an
    /// approval, as
    /// [`PendingTransactions::without_tan`](crate::op::PendingTransactions::without_tan):
    /// for a query the user did not ask for. Refused before sending
    /// ([`NotOffered::AuthenticationRequired`](crate::error::NotOffered::AuthenticationRequired))
    /// where it would carry `HKTAN`; an [`Error::Rejected`] with 9075, not
    /// sent again, where the bank demands one against its `HIPINS`; never a
    /// challenge.
    #[must_use]
    pub fn without_tan(mut self) -> Self {
        self.without_tan = true;
        self
    }

    /// The account debited.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The bank's order id ("Auftragsidentifikation").
    pub fn order_id(&self) -> &OrderId {
        &self.order_id
    }

    /// Whether the request must not need a TAN
    /// ([`InstantStatus::without_tan`]).
    pub fn is_without_tan(&self) -> bool {
        self.without_tan
    }
}

impl sealed::Sealed for InstantStatus {}

impl Operation for InstantStatus {
    type Output = InstantPaymentStatus;
    const KIND: OperationKind = OperationKind::InstantStatus;

    /// `HKIPS` with the account, the pain.001 schemas of `HIIPSS` (or of
    /// `HISPAS` if it lists none) and the order id [Messages C.10.2.9.2].
    /// Reading: no order, so a lost answer leaves nothing in doubt.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkips>()?;
        cx.permitted(&self.account, Hkips::ID)?;
        let own = cx.parameters::<HiipssV1>().map(|hiipss| hiipss.parameters.formats).unwrap_or_default();
        let formats = if own.is_empty() { transfer_schemas(cx) } else { own };
        let order_id = WireOrderId::new(self.order_id.as_str())
            .map_err(|_| Error::Invalid(EncodeError::Invalid { field: "order_id" }))?;
        let segment = HkipsV1 { account: kti(&self.account, cx)?, formats: SupportedPainMessages(formats), order_id };
        Ok(Plan::new(Hkips::ID).segment(segment).unattended(self.without_tan))
    }

    /// `HIIPS`: order id, state and, if the bank sends it, the payment.
    /// While the payment is not final the answer carries 3045.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<InstantPaymentStatus, Error> {
        let hiips = answer
            .responses::<HiipsV1>()?
            .into_iter()
            .next()
            .ok_or(Error::Protocol(ProtocolError::MissingSegment(HiipsV1::ID)))?;
        let document = match (hiips.descriptor, hiips.document) {
            (Some(descriptor), Some(document)) => {
                Some(Payload::new(PayloadFormat::Sepa(descriptor), document.into_bytes()))
            }
            (None, Some(document)) => Some(Payload::new(PayloadFormat::Other, document.into_bytes())),
            _ => None,
        };
        Ok(InstantPaymentStatus {
            order_id: OrderId::from_wire(hiips.order_id.as_str().to_owned()),
            status: hiips.status.map(payment_status),
            document,
        })
    }
}

/// The state of a SEPA order as the segment codes it [Messages D, "Status
/// SEPA-Auftrag"].
pub(crate) fn payment_status(status: SepaOrderStatus) -> PaymentStatus {
    match status {
        SepaOrderStatus::Scheduled => PaymentStatus::Scheduled,
        SepaOrderStatus::RejectedByFirstAgent => PaymentStatus::RejectedByFirstAgent,
        SepaOrderStatus::InProgress => PaymentStatus::InProcess,
        SepaOrderStatus::ProcessedByCreditor => PaymentStatus::ProcessedByCreditor,
        SepaOrderStatus::RTransaction => PaymentStatus::ReturnInitiated,
        SepaOrderStatus::Failed => PaymentStatus::Failed,
        SepaOrderStatus::Executed => PaymentStatus::Executed,
        SepaOrderStatus::RejectedByPayerBank => PaymentStatus::RejectedByPayerBank,
        SepaOrderStatus::RejectedByPayeeBank => PaymentStatus::RejectedByPayeeBank,
        SepaOrderStatus::Other(_) => PaymentStatus::Unknown,
    }
}

/// The bank's answer to [`InstantStatus`] (`HIIPS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstantPaymentStatus {
    order_id: OrderId,
    status: Option<PaymentStatus>,
    document: Option<Payload>,
}

impl InstantPaymentStatus {
    /// The bank's order id.
    pub fn order_id(&self) -> &OrderId {
        &self.order_id
    }

    /// The state of the payment, if the bank reports one. While it is not
    /// final the reply's feedback carries return code 3045.
    pub fn status(&self) -> Option<PaymentStatus> {
        self.status
    }

    /// The payment as the bank holds it (pain.001), if it sends it.
    pub fn document(&self) -> Option<&Payload> {
        self.document.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_arrival_and_rejections_are_final() {
        assert!(PaymentStatus::Executed.is_final());
        assert!(PaymentStatus::RejectedByPayeeBank.is_final());
        assert!(!PaymentStatus::InProcess.is_final());
        assert!(!PaymentStatus::Scheduled.is_final());
        assert!(!PaymentStatus::ProcessedByCreditor.is_final());
    }
}
