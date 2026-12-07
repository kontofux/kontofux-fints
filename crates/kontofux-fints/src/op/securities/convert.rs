//! Between the values of the securities operations and the elements and
//! groups of their segments [Messages D]: what a request sends and what
//! an answer reports.

use super::{ImportantInformation, InformationRef, SecuritiesOrderReceipt, SecuritiesOrderRef, TargetMarketCriterion};
use crate::dialog::plan::{AnswerCx, PlanCx};
use crate::error::{Error, ProtocolError};
use crate::feedback::ReturnCode;
use crate::payload::{Payload, PayloadFormat};
use crate::types::{self, AccountRef, Date, OrderNumber, Time};
use crate::v3::message::MessageError;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::securities::{
    ImportantInformation as InformationElement, InformationReference, TargetMarket,
};
use crate::v3::segment::element::{An, Bytes, Num};
use crate::v3::segment::group::{Ktv, Tsp};
use crate::v3::segment::{EncodeError, SegmentError};

/// "Zunächst Wertpapierinformationen lesen und dann ggf. den Auftrag erneut
/// senden" [Messages C.4.1.2.3, C.4.1.3.2, C.4.1.4].
const HELD_BACK: u16 = 3060;

fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}

/// "Auftragsidentifikation" and "Ordernummer" of `order` as elements.
pub(super) fn identifiers(order: &SecuritiesOrderRef) -> Result<(Option<OrderId>, Option<OrderId>), Error> {
    let element = |value: Option<&str>, field| value.map(OrderId::new).transpose().map_err(|_| invalid(field));
    let (id, number) = (order.order_id().map(types::OrderId::as_str), order.order_number().map(OrderNumber::as_str));
    Ok((element(id, "order_id")?, element(number, "order_number")?))
}

/// An Auftragsidentifikation as the bank sent it.
pub(super) fn order_id(id: Option<OrderId>) -> Option<types::OrderId> {
    id.map(|id| types::OrderId::from_wire(id.as_str().to_owned()))
}

/// An Ordernummer as the bank sent it.
pub(super) fn order_number(number: Option<OrderId>) -> Option<OrderNumber> {
    number.map(|number| OrderNumber::from_wire(number.as_str().to_owned()))
}

/// "Referenz auf wichtige Informationen" of each acknowledged notice.
pub(super) fn references(information: &[InformationRef]) -> Result<Vec<InformationReference>, Error> {
    information
        .iter()
        .map(|reference| {
            let category = reference.category().map(An::new).transpose().map_err(|_| invalid("information"))?;
            let version = Num::new(u64::from(reference.version())).map_err(|_| invalid("information"))?;
            Ok(InformationReference { kind: reference.kind(), category, date: reference.date(), version })
        })
        .collect()
}

/// The acknowledged notices where the bank's parameters make them
/// mandatory ("C: M … wenn „Wichtige Informationen verpflichtend“ (BPD) =
/// „J“, N: sonst" [Messages C.4.1.2.3, C.4.1.4]); none otherwise.
pub(super) fn mandatory_references(
    information: &[InformationRef],
    mandatory: bool,
) -> Result<Vec<InformationReference>, Error> {
    if mandatory { references(information) } else { Ok(Vec::new()) }
}

/// The important information of an answer, as the application shows it.
pub(super) fn important_information(elements: Vec<InformationElement>) -> Vec<ImportantInformation> {
    elements
        .into_iter()
        .filter_map(|element| {
            // `num ..3` cannot exceed 999, so the conversion always holds.
            let version = u16::try_from(element.version.get()).ok()?;
            let category = element.category.as_ref().map(An::as_str);
            let reference = InformationRef::new(element.kind, category, element.date, version).ok()?;
            Some(ImportantInformation { reference, notice: element.notice.as_str().to_owned() })
        })
        .collect()
}

/// "Zielmarktdaten" as criteria.
pub(super) fn target_market(market: Option<TargetMarket>) -> Vec<TargetMarketCriterion> {
    market.map_or_else(Vec::new, |TargetMarket(records)| {
        records
            .into_iter()
            .map(|record| TargetMarketCriterion {
                criterion: record.criterion.as_str().to_owned(),
                positive: record.positive.as_ref().map(|value| value.as_str().to_owned()),
                negative: record.negative.as_ref().map(|value| value.as_str().to_owned()),
            })
            .collect()
    })
}

/// The receipt fields every order transaction's answer shares, with
/// whether the answer carries 3060 for the request.
pub(super) struct Common {
    pub(super) resend_required: bool,
    pub(super) order_id: Option<OrderId>,
    pub(super) order_number: Option<OrderId>,
    pub(super) status: Option<super::SecuritiesOrderStatus>,
    pub(super) information: Option<String>,
    pub(super) important_information: Vec<InformationElement>,
}

impl Common {
    /// No answer segment: a bank that answers with return codes only.
    pub(super) fn empty() -> Self {
        Self {
            resend_required: false,
            order_id: None,
            order_number: None,
            status: None,
            information: None,
            important_information: Vec::new(),
        }
    }

    /// The receipt with these fields; the others empty.
    pub(super) fn receipt(self, answer: &AnswerCx<'_, '_>) -> SecuritiesOrderReceipt {
        SecuritiesOrderReceipt {
            resend_required: self.resend_required,
            held_back: held_back(answer),
            order_id: order_id(self.order_id),
            order_number: order_number(self.order_number),
            status: self.status,
            information: self.information,
            important_information: important_information(self.important_information),
            ..SecuritiesOrderReceipt::default()
        }
    }
}

/// Whether the answer holds the request back with 3060. Only a code for
/// the request's segments counts: 3060 for the message means "Teilweise
/// liegen Warnungen/Hinweise vor" (Rückmeldungscodes).
pub(super) fn held_back(answer: &AnswerCx<'_, '_>) -> bool {
    ReturnCode::new(HELD_BACK).is_ok_and(|code| answer.code(code).is_some())
}

/// A binary document of an answer as a payload of `format`.
pub(super) fn payload(format: PayloadFormat, bytes: Option<Bytes>) -> Option<Payload> {
    bytes.map(|bytes| Payload::new(format, bytes.into_bytes()))
}

/// A timestamp of an answer.
pub(super) fn moment(tsp: Option<Tsp>) -> Option<(Date, Option<Time>)> {
    tsp.map(|tsp| (tsp.date, tsp.time))
}

/// The depot of an answer: the account of the user parameter data where
/// they list it, its national form otherwise.
pub(super) fn depot(ktv: &Ktv, answer: &AnswerCx<'_, '_>) -> Result<AccountRef, Error> {
    let malformed =
        || Error::Protocol(ProtocolError::Unreadable(MessageError::Segment(SegmentError::malformed("depot"))));
    let bank = crate::state::bank_code(&ktv.bank).ok_or_else(malformed)?;
    let subaccount = ktv.subaccount.as_ref().map(An::as_str);
    let national = AccountRef::national(ktv.number.as_str(), subaccount, bank).map_err(|_| malformed())?;
    Ok(answer.user_account(&national).map_or(national, |known| known.reference().clone()))
}

/// The depot of a request as `ktv`, in its national form.
pub(super) fn depot_element(depot: &AccountRef, cx: &PlanCx<'_>) -> Result<Ktv, Error> {
    crate::op::address::ktv(&crate::op::address::national(depot, cx))
}
