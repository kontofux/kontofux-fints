//! What the order transactions return, and the values they share: the
//! identification of an order and the bank's important information.

use std::fmt;

use super::{InformationKind, SecuritiesOrderStatus};
use crate::payload::Payload;
use crate::types::{Date, InvalidReason, InvalidValue, OrderId, OrderNumber, check_an};

/// How the bank knows an order: its Auftragsidentifikation (the technical
/// id of the submission), its Ordernummer (the number of the order system),
/// or both. "Es muss jedoch eine von beiden belegt sein" [Messages C.4].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecuritiesOrderRef {
    pub(super) order_id: Option<OrderId>,
    pub(super) order_number: Option<OrderNumber>,
}

impl SecuritiesOrderRef {
    /// The order with this Auftragsidentifikation.
    pub fn by_id(order_id: OrderId) -> Self {
        Self { order_id: Some(order_id), order_number: None }
    }

    /// The order with this Ordernummer.
    pub fn by_number(order_number: OrderNumber) -> Self {
        Self { order_id: None, order_number: Some(order_number) }
    }

    /// The same order, also known under this Ordernummer.
    #[must_use]
    pub fn with_number(mut self, order_number: OrderNumber) -> Self {
        self.order_number = Some(order_number);
        self
    }

    /// The Auftragsidentifikation, if known.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// The Ordernummer, if known.
    pub fn order_number(&self) -> Option<&OrderNumber> {
        self.order_number.as_ref()
    }
}

/// Which version of the bank's important information the customer holds
/// ("Referenz auf wichtige Informationen" [Messages D]): what an order names
/// where the bank requires it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InformationRef {
    kind: InformationKind,
    category: Option<String>,
    date: Date,
    version: u16,
}

impl InformationRef {
    /// "Versionsnummer" is `num ..3`, "Kategorie" `an ..30` [Messages D].
    const MAX_VERSION: u16 = 999;
    const MAX_CATEGORY: usize = 30;

    /// A reference to the information of `kind` and `category` in
    /// `version` of `date`.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(kind: InformationKind, category: Option<&str>, date: Date, version: u16) -> Result<Self, InvalidValue> {
        if let Some(category) = category {
            check_an("information category", category, Self::MAX_CATEGORY)?;
        }
        if version > Self::MAX_VERSION {
            return Err(InvalidValue::new("information version", InvalidReason::OutOfRange));
        }
        Ok(Self { kind, category: category.map(str::to_owned), date, version })
    }

    /// General or special information.
    pub fn kind(&self) -> InformationKind {
        self.kind
    }

    /// The category of securities, for special information.
    pub fn category(&self) -> Option<&str> {
        self.category.as_deref()
    }

    /// The date of the version.
    pub fn date(&self) -> Date {
        self.date
    }

    /// The version number.
    pub fn version(&self) -> u16 {
        self.version
    }
}

/// A notice of the bank the customer must be shown and must confirm before
/// the order it came with can be given ("Wichtige Informationen"
/// [Messages D, C.4.1.2.3]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImportantInformation {
    pub(crate) reference: InformationRef,
    pub(crate) notice: String,
}

impl ImportantInformation {
    /// Kind, category, date and version: what an order names once the
    /// customer has confirmed the notice ([`super::SecuritiesOrder::acknowledging`]).
    pub fn reference(&self) -> &InformationRef {
        &self.reference
    }

    /// The text to show ("Wertpapierhinweis").
    pub fn notice(&self) -> &str {
        &self.notice
    }
}

/// One criterion of the target market of a security ("Datensatz
/// Zielmarkt" [Messages D]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TargetMarketCriterion {
    pub(crate) criterion: String,
    pub(crate) positive: Option<String>,
    pub(crate) negative: Option<String>,
}

impl TargetMarketCriterion {
    /// "Bezeichnung Kriterium".
    pub fn criterion(&self) -> &str {
        &self.criterion
    }

    /// "Produktkriteriumsausprägung".
    pub fn positive(&self) -> Option<&str> {
        self.positive.as_deref()
    }

    /// "Negative Produktkriteriumsausprägung".
    pub fn negative(&self) -> Option<&str> {
        self.negative.as_deref()
    }
}

/// What the bank answers to a securities order, a change or a
/// cancellation (`HIWPO`, `HIWOA`, `HIWPS`). Elements a transaction does
/// not have are absent.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct SecuritiesOrderReceipt {
    pub(crate) resend_required: bool,
    /// Return code 3060 for the request: "Zunächst Wertpapierinformationen
    /// lesen und dann ggf. den Auftrag erneut senden".
    pub(crate) held_back: bool,
    pub(crate) order_id: Option<OrderId>,
    pub(crate) order_number: Option<OrderNumber>,
    pub(crate) previous_order_id: Option<OrderId>,
    pub(crate) previous_order_number: Option<OrderNumber>,
    pub(crate) split_order_number: Option<OrderNumber>,
    pub(crate) status: Option<SecuritiesOrderStatus>,
    pub(crate) information: Option<String>,
    pub(crate) execution_notice: Option<Payload>,
    pub(crate) settlement: Option<Payload>,
    pub(crate) ex_ante_costs: Option<Payload>,
    pub(crate) target_market: Vec<TargetMarketCriterion>,
    pub(crate) important_information: Vec<ImportantInformation>,
}

impl SecuritiesOrderReceipt {
    /// "Erneutes Senden erforderlich": the bank has not taken the order
    /// yet. Show the [`Self::important_information`] (and the
    /// [`Self::information`]), let the user confirm, and submit again
    /// ([`super::SecuritiesOrder::confirming`]); for a change or a
    /// cancellation, send the same request again with the information
    /// acknowledged.
    pub fn resend_required(&self) -> bool {
        self.resend_required
    }

    /// Whether the bank waits for the user's confirmation before it
    /// executes the order: "Erneutes Senden erforderlich" is `J`, or the
    /// answer carries return code 3060 ("Zunächst Wertpapierinformationen
    /// lesen und dann ggf. den Auftrag erneut senden") or new
    /// [`Self::important_information`] — even where "Erneutes Senden
    /// erforderlich" is `N` [Messages C.4 "Angemessenheit", C.4.1.2.3].
    ///
    /// An application that checks only [`Self::resend_required`] could take
    /// an order the bank holds back for its information as given: check
    /// this instead, show the information and let the user decide.
    pub fn confirmation_required(&self) -> bool {
        self.resend_required || self.held_back || !self.important_information.is_empty()
    }

    /// The Auftragsidentifikation the bank gave the order, if any.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// The Ordernummer, if any.
    pub fn order_number(&self) -> Option<&OrderNumber> {
        self.order_number.as_ref()
    }

    /// The order as a later request names it; `None` if the bank gave
    /// neither identifier.
    pub fn reference(&self) -> Option<SecuritiesOrderRef> {
        match (&self.order_id, &self.order_number) {
            (None, None) => None,
            (order_id, order_number) => {
                Some(SecuritiesOrderRef { order_id: order_id.clone(), order_number: order_number.clone() })
            }
        }
    }

    /// A change only: the Auftragsidentifikation the order had before, where
    /// the bank replaced it ("Auftragsidentifikation alt").
    pub fn previous_order_id(&self) -> Option<&OrderId> {
        self.previous_order_id.as_ref()
    }

    /// A change only: the Ordernummer the order had before.
    pub fn previous_order_number(&self) -> Option<&OrderNumber> {
        self.previous_order_number.as_ref()
    }

    /// An order only: the number of a split part ("Ordernummer Splitting").
    pub fn split_order_number(&self) -> Option<&OrderNumber> {
        self.split_order_number.as_ref()
    }

    /// The state the bank reports. Accepted (1, 2) does not mean executed,
    /// changed or cancelled: only a later order status says so.
    pub fn status(&self) -> Option<SecuritiesOrderStatus> {
        self.status
    }

    /// "Auftragsbezogene Informationen": the bank's text about the order,
    /// for example why it must be confirmed.
    pub fn information(&self) -> Option<&str> {
        self.information.as_deref()
    }

    /// An order only: the execution notice, MT 513
    /// ([`PayloadFormat::Mt513`](crate::payload::PayloadFormat::Mt513)).
    pub fn execution_notice(&self) -> Option<&Payload> {
        self.execution_notice.as_ref()
    }

    /// An order only: the settlement, MT 515
    /// ([`PayloadFormat::Mt515`](crate::payload::PayloadFormat::Mt515)).
    pub fn settlement(&self) -> Option<&Payload> {
        self.settlement.as_ref()
    }

    /// An order only: the ex-ante disclosure of costs, a PDF as the bank
    /// sent it (base64 where its parameters say so).
    pub fn ex_ante_costs(&self) -> Option<&Payload> {
        self.ex_ante_costs.as_ref()
    }

    /// An order only: the target market of the security.
    pub fn target_market(&self) -> &[TargetMarketCriterion] {
        &self.target_market
    }

    /// New important information the customer must be shown and must
    /// confirm, from every answer segment.
    pub fn important_information(&self) -> &[ImportantInformation] {
        &self.important_information
    }
}

/// The bank's text about the order may be personal: shown as present or
/// not.
impl fmt::Debug for SecuritiesOrderReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecuritiesOrderReceipt")
            .field("resend_required", &self.resend_required)
            .field("held_back", &self.held_back)
            .field("order_id", &self.order_id)
            .field("order_number", &self.order_number)
            .field("status", &self.status)
            .field("has_information", &self.information.is_some())
            .field("important_information", &self.important_information.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn information() -> ImportantInformation {
        let date = Date::new(2026, 12, 1).unwrap();
        let reference = InformationRef::new(InformationKind::General, None, date, 4).unwrap();
        ImportantInformation { reference, notice: "Bitte beachten Sie die Risikohinweise.".to_owned() }
    }

    #[test]
    fn a_plain_receipt_needs_no_confirmation() {
        let receipt = SecuritiesOrderReceipt { order_id: Some(OrderId::new("WPO-1").unwrap()), ..Default::default() };
        assert!(!receipt.confirmation_required());
    }

    #[test]
    fn a_resend_request_needs_confirmation() {
        let receipt = SecuritiesOrderReceipt { resend_required: true, ..Default::default() };
        assert!(receipt.confirmation_required());
    }

    #[test]
    fn return_code_3060_needs_confirmation_without_a_resend_request() {
        let receipt = SecuritiesOrderReceipt { held_back: true, ..Default::default() };
        assert!(!receipt.resend_required());
        assert!(receipt.confirmation_required());
    }

    #[test]
    fn new_important_information_needs_confirmation_without_a_resend_request() {
        let receipt = SecuritiesOrderReceipt { important_information: vec![information()], ..Default::default() };
        assert!(!receipt.resend_required());
        assert!(receipt.confirmation_required());
    }
}
