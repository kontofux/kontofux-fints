//! What the payment operations share: the pain document as a segment
//! element, the schemas a bank accepts, amounts, single bookings of a
//! batch, the conversion of instant payments, and the order id of a
//! receipt. Credit transfers (pain.001) and direct debits (pain.008) alike.

use super::receipt::OrderReceipt;
use super::schemas;
use crate::dialog::plan::{AnswerCx, PlanCx};
use crate::error::{Error, NotOffered};
use crate::feedback::ReturnCode;
use crate::payload::{RequestedExecution, SepaDocument};
use crate::state::SepaOrder;
use crate::types::{Amount, OrderId, SegmentId, SepaDescriptor};
use crate::v3::segment::EncodeError;
use crate::v3::segment::business::OrderId as WireOrderId;
use crate::v3::segment::element::Bytes;
use crate::v3::segment::group::Btg;

/// The pain message a business transaction carries: which of the schemas
/// in `HISPAS` apply to it [Messages C.10.1.5 "Unterstützte SEPA pain
/// messages"].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PainMessage {
    /// "SEPA Überweisung Kunde-Bank": pain.001.
    CreditTransfer,
    /// "SEPA Lastschrift Kunde-Bank": pain.008.
    DirectDebit,
}

impl PainMessage {
    /// The message's part of a schema name.
    fn name(self) -> &'static str {
        match self {
            Self::CreditTransfer => "pain.001",
            Self::DirectDebit => "pain.008",
        }
    }

    /// Whether `descriptor` names a schema of the message.
    pub(crate) fn names(self, descriptor: &SepaDescriptor) -> bool {
        descriptor.as_str().contains(self.name())
    }
}

/// The pain document, unchanged, as "SEPA pain message" (`bin`).
pub(crate) fn document(document: &SepaDocument) -> Result<Bytes, Error> {
    Bytes::new(document.xml().to_vec()).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "document" }))
}

/// An amount as `btg` (Messages B.3.2): "Summenfeld" of a batch.
pub(crate) fn btg(amount: Amount) -> Btg {
    Btg { value: amount.value, currency: amount.currency }
}

/// The credit transfer schemas (pain.001) the bank lists in `HISPAS`,
/// exactly as it spells them [Messages C.10.1.5].
pub(crate) fn transfer_schemas(cx: &PlanCx<'_>) -> Vec<SepaDescriptor> {
    schemas(cx, PainMessage::CreditTransfer)
}

/// The schemas of `message` the bank lists in `HISPAS`, exactly as it
/// spells them [Messages C.10.1.5].
pub(crate) fn schemas(cx: &PlanCx<'_>, message: PainMessage) -> Vec<SepaDescriptor> {
    let listed = cx.state().bank().map(|bank| bank.sepa_descriptors().to_vec()).unwrap_or_default();
    listed.into_iter().filter(|descriptor| message.names(descriptor)).collect()
}

/// The schemas of `message` a transaction accepts: those of its own
/// parameters ("Unterstützte SEPA-Datenformate", version 2 of several
/// transactions), or the ones of `HISPAS` if it lists none [Messages D].
pub(crate) fn accepted_schemas(own: &[SepaDescriptor], cx: &PlanCx<'_>, message: PainMessage) -> Vec<SepaDescriptor> {
    match own.is_empty() {
        true => schemas(cx, message),
        false => own.iter().filter(|descriptor| message.names(descriptor)).cloned().collect(),
    }
}

/// The bank's spelling of the document's schema, which must be one of the
/// "SEPA Überweisung Kunde-Bank" schemas (pain.001) that `HISPAS` lists
/// [Messages C.10.1.5, C.10.2.1 "Erlaubtes Schema lt. HISPAS"]: a credit
/// transfer without a list of its own ([`order_schema`]).
pub(crate) fn accepted_schema(
    document: &SepaDocument,
    cx: &PlanCx<'_>,
    segment: SegmentId,
) -> Result<SepaDescriptor, Error> {
    order_schema(document, cx, SepaOrder::Transfer, 1, segment)
}

/// The bank's spelling of the document's schema among those `order`
/// accepts in `version` of its segment (its own list where the parameters
/// have one, `HISPAS` otherwise; [`crate::state::Capabilities::sepa_schemas`]),
/// compared by message and version; refused before sending otherwise
/// [Messages C.10.2.9.1, C.10.2.5.4.1, D "Unterstützte SEPA-Datenformate"].
pub(crate) fn order_schema(
    document: &SepaDocument,
    cx: &PlanCx<'_>,
    order: SepaOrder,
    version: u16,
    segment: SegmentId,
) -> Result<SepaDescriptor, Error> {
    schemas::checked(document, &crate::state::accepted_schemas(cx.state(), order, Some(version)), segment)
}

/// "Umwandlung nach SEPA-Überweisung zulässig" of an instant payment or
/// batch, version 2: mandatory where the bank's parameters allow the
/// conversion ("… erlaubt" = J), not allowed otherwise [Messages
/// C.10.2.9.1.2, C.10.3.5.1.2]. Asking for a conversion the bank does not
/// allow is refused before sending.
pub(crate) fn conversion(asked: bool, allowed: bool, segment: SegmentId) -> Result<Option<bool>, Error> {
    match (allowed, asked) {
        (true, _) => Ok(Some(asked)),
        (false, false) => Ok(None),
        (false, true) => Err(conversion_not_allowed(segment)),
    }
}

/// "Einzelbuchung gewünscht" of a batch: sent only where the application
/// asks for single bookings and the bank allows the choice
/// ("Einzelbuchung erlaubt"); asking where the bank does not allow it is
/// refused before sending [Messages C.10.3.1.1, C.10.3.2.2.1].
pub(crate) fn single_booking(asked: bool, allowed: bool, segment: SegmentId) -> Result<Option<bool>, Error> {
    match (asked, allowed) {
        (false, _) => Ok(None),
        (true, true) => Ok(Some(true)),
        (true, false) => Err(Error::NotOffered(NotOffered::NotAllowed { segment, what: "asking for single bookings" })),
    }
}

/// The refusal of a conversion the bank does not allow.
pub(crate) fn conversion_not_allowed(segment: SegmentId) -> Error {
    Error::NotOffered(NotOffered::NotAllowed { segment, what: "converting an instant payment" })
}

/// Whether the document of a single order must request an execution date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dated {
    /// A transfer at once (`HKCCS`, `HKIPZ`) or a standing order, whose
    /// dates are in the segment: the document must not name a day.
    Never,
    /// A scheduled transfer (`HKCSE`): the day is in the document.
    Always,
}

/// The document facts every single order checks, where the document's
/// writer stated them: one transaction ([Messages C.10.2]: several are a
/// batch, `HKCCM`, `HKIPM`, `HKDME`, `HKBME` [Messages C.10.3]), named
/// `what` in the error; and for a credit transfer (`dated`) the requested
/// execution its transaction needs [Messages C.10.2.1, C.10.2.2.1].
pub(crate) fn single(document: &SepaDocument, what: &'static str, dated: Option<Dated>) -> Result<(), Error> {
    if document.transactions().is_some_and(|count| count != 1) {
        return Err(Error::Invalid(EncodeError::Inconsistent { field: what }));
    }
    match (dated, document.requested_execution()) {
        (Some(Dated::Never), Some(RequestedExecution::On(_))) => {
            Err(Error::Invalid(EncodeError::Inconsistent { field: "execution_date" }))
        }
        (Some(Dated::Always), Some(RequestedExecution::AsSoonAsPossible)) => {
            Err(Error::Invalid(EncodeError::Missing { field: "execution_date" }))
        }
        _ => Ok(()),
    }
}

/// The receipt of an accepted order: its order id where the bank's data
/// segment (or the order acted on) names one, the processing reference of
/// return code 3070 if the bank gave one [Messages C.10.2.1], and the
/// order's payee check.
pub(crate) fn receipt(answer: &AnswerCx<'_, '_>, order_id: Option<&WireOrderId>) -> OrderReceipt {
    let reference = answer
        .code(ReturnCode::PROCESSING_REFERENCE)
        .and_then(|feedback| feedback.parameters().first())
        .filter(|reference| !reference.is_empty())
        .cloned();
    let order_id = order_id.map(|id| OrderId::from_wire(id.as_str().to_owned()));
    OrderReceipt::new(order_id, reference).with_payee(answer.payee())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_is_sent_exactly_where_the_bank_allows_it() {
        let segment = SegmentId::from_static("HKIPZ");
        assert_eq!(conversion(false, true, segment).unwrap(), Some(false), "mandatory, so N");
        assert_eq!(conversion(true, true, segment).unwrap(), Some(true));
        assert_eq!(conversion(false, false, segment).unwrap(), None);
        assert!(matches!(conversion(true, false, segment), Err(Error::NotOffered(NotOffered::NotAllowed { .. }))));
    }
}
