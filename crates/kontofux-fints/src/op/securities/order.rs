//! A securities order: `HKWPO` [Messages C.4.1.2.3].

use super::convert::{self, Common};
use super::{InformationRef, SecuritiesOrderReceipt, SecuritiesOrderRef};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::address::kti;
use crate::payload::PayloadFormat;
use crate::sealed;
use crate::types::{AccountRef, OrderRef};
use crate::v3::segment::business::securities::order::{HiwpoV5, HiwposV5, Hkwpo, HkwpoV5};
use crate::v3::segment::element::{An, Bytes, Txt};
use crate::v3::segment::{EncodeError, Family};

/// Submits a securities order (`HKWPO`): shares, bonds, warrants and, where
/// the bank offers no fund order of its own, funds [Messages C.4.1.2].
///
/// The order is an MT 502 "(erweitert)", SRG 2002 [Messages C.4.1.2.3,
/// Datenformate C.1.2]: its depot (`B2:97A:` `SAFE`) is the depot of the
/// request, its cash account (`B2:97A:` `CASH`) the
/// [`SecuritiesOrder::clearing_account`]. The library carries it and does
/// not read it; `kontofux-fints-formats` writes it from typed values
/// (`mt502::write`) and makes this operation with both accounts taken from
/// the same values (`bridge::securities_order`).
///
/// Before the order, the application must have let the user see what the
/// law requires (the key information document of [`SecuritiesOrder::kid`],
/// the sales prospectus of a fund [Messages C.4 "OGAW-IV"]); the bank may
/// still hold the order back for its important information
/// ([`SecuritiesOrderReceipt::resend_required`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecuritiesOrder {
    depot: AccountRef,
    order: Vec<u8>,
    confirmation: Option<Confirmation>,
    clearing_account: Option<AccountRef>,
    priips_id: Option<String>,
    kid: Option<(String, String)>,
    information: Vec<InformationRef>,
    reference: Option<OrderRef>,
}

/// What a confirmation of an order the bank held back carries.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Confirmation {
    order: SecuritiesOrderRef,
    resend_document: bool,
}

impl SecuritiesOrder {
    /// The order `mt502` for `depot`, submitted for the first time.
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
    /// use kontofux_fints::op::SecuritiesOrder;
    ///
    /// // The MT 502 order, written for example by `kontofux-fints-formats`.
    /// let mt502 = b":16R:GENL\r\n".to_vec();
    /// let step = access.execute(&credentials, SecuritiesOrder::new(account, mt502))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(depot: impl Into<AccountRef>, mt502: Vec<u8>) -> Self {
        Self {
            depot: depot.into(),
            order: mt502,
            confirmation: None,
            clearing_account: None,
            priips_id: None,
            kid: None,
            information: Vec::new(),
            reference: None,
        }
    }

    /// The same order, submitted again to confirm it after the bank held
    /// it back (`receipt` with [`SecuritiesOrderReceipt::resend_required`]):
    /// with the receipt's Auftragsidentifikation and Ordernummer, and with
    /// the MT 502 only where the bank asked for the whole order again
    /// [Messages C.4.1.2.3 "Wertpapierorder": "Beim Wert „N“ kann das Feld
    /// bei der Bestätigung leer bleiben"]. A receipt without either
    /// identifier cannot be confirmed: the order is then sent as new.
    #[must_use]
    pub fn confirming(mut self, receipt: &SecuritiesOrderReceipt) -> Self {
        self.confirmation =
            receipt.reference().map(|order| Confirmation { order, resend_document: receipt.resend_required() });
        self
    }

    /// The important information the user has read and confirmed, by
    /// reference ("Referenz auf wichtige Informationen"). Sent where the
    /// bank's parameters make it mandatory.
    #[must_use]
    pub fn acknowledging(mut self, information: impl IntoIterator<Item = InformationRef>) -> Self {
        self.information = information.into_iter().collect();
        self
    }

    /// The cash account of the order ("Verrechnungskonto", as `kti`):
    /// mandatory where the bank's parameters say so, refused before sending
    /// if it is missing there.
    #[must_use]
    pub fn clearing_account(mut self, account: impl Into<AccountRef>) -> Self {
        self.clearing_account = Some(account.into());
        self
    }

    /// The PRIIPs identification a master data query returned for the
    /// security; must be sent where it was returned [Messages C.4.1.2.3].
    #[must_use]
    pub fn priips(mut self, id: &str) -> Self {
        self.priips_id = Some(id.to_owned());
        self
    }

    /// The link to the key information document and its version, as a
    /// master data query returned them; both must be sent where they were
    /// returned [Messages C.4.1.2.3].
    #[must_use]
    pub fn kid(mut self, link: &str, version: &str) -> Self {
        self.kid = Some((link.to_owned(), version.to_owned()));
        self
    }

    /// Gives the order the application's own reference ([`OrderRef`]),
    /// never sent, carried on every request and challenge of the order.
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The depot.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// The MT 502.
    pub fn document(&self) -> &[u8] {
        &self.order
    }

    /// The order this submission confirms, if it is a confirmation.
    pub fn confirms(&self) -> Option<&SecuritiesOrderRef> {
        self.confirmation.as_ref().map(|confirmation| &confirmation.order)
    }

    /// The important information acknowledged.
    pub fn acknowledged(&self) -> &[InformationRef] {
        &self.information
    }
}

impl sealed::Sealed for SecuritiesOrder {}

impl Operation for SecuritiesOrder {
    type Output = SecuritiesOrderReceipt;
    const KIND: OperationKind = OperationKind::SecuritiesOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKWPO` 5, submitted as an order: the depot as `ktv`; on a
    /// confirmation the identifiers of the receipt and the MT 502 only if
    /// the bank asked for it again; the clearing account as `kti`; PRIIPs
    /// id and KID link as given; the acknowledged information where
    /// "Wichtige Informationen verpflichtend" is `J`. Refused before
    /// sending if the bank does not offer the transaction, the UPD do not
    /// permit it for the depot, the clearing account is missing where the
    /// BPD make it mandatory ([`Error::Invalid`]), or a value does not fit
    /// its element.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkwpo>()?;
        cx.permitted(&self.depot, Hkwpo::ID)?;
        let parameters = cx.parameters::<HiwposV5>().map(|hiwpos| hiwpos.parameters);
        let clearing_mandatory = parameters.as_ref().is_some_and(|p| p.clearing_account_mandatory);
        if clearing_mandatory && self.clearing_account.is_none() {
            return Err(Error::Invalid(EncodeError::Missing { field: "clearing_account" }));
        }
        let (order_id, order_number) = match &self.confirmation {
            Some(confirmation) => convert::identifiers(&confirmation.order)?,
            None => (None, None),
        };
        let information_mandatory = parameters.as_ref().is_some_and(|p| p.information_mandatory);
        let (kid_link, kid_version) = self.kid_elements()?;
        let segment = HkwpoV5 {
            depot: convert::depot_element(&self.depot, cx)?,
            order_id,
            order_number,
            order: self.order_element()?,
            clearing_account: self.clearing_account.as_ref().map(|account| kti(account, cx)).transpose()?,
            priips_id: self.priips_id.as_deref().map(An::new).transpose().map_err(|_| invalid("priips_id"))?,
            kid_link,
            kid_version,
            max_entries: None,
            touchdown: None,
            information: convert::mandatory_references(&self.information, information_mandatory)?,
        };
        Ok(Plan::new(Hkwpo::ID).segment(segment))
    }

    /// The receipt of the first `HIWPO`, with the important information of
    /// all of them.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<SecuritiesOrderReceipt, Error> {
        let mut answers = answer.responses::<HiwpoV5>()?.into_iter();
        let Some(first) = answers.next() else {
            return Ok(Common::empty().receipt(answer));
        };
        let mut important = first.important_information;
        important.extend(answers.flat_map(|hiwpo| hiwpo.important_information));
        let common = Common {
            resend_required: first.resend_required,
            order_id: first.order_id,
            order_number: first.order_number,
            status: first.status,
            information: first.information.map(|text| text.as_str().to_owned()),
            important_information: important,
        };
        Ok(SecuritiesOrderReceipt {
            split_order_number: convert::order_number(first.split_order_number),
            execution_notice: convert::payload(PayloadFormat::Mt513, first.execution_notice),
            settlement: convert::payload(PayloadFormat::Mt515, first.settlement),
            ex_ante_costs: convert::payload(PayloadFormat::Pdf, first.ex_ante_costs),
            target_market: convert::target_market(first.target_market),
            ..common.receipt(answer)
        })
    }
}

impl SecuritiesOrder {
    /// The MT 502 as sent: on the first submission, and on a confirmation
    /// only where the bank asked for the whole order again.
    fn order_element(&self) -> Result<Option<Bytes>, Error> {
        let send = self.confirmation.as_ref().is_none_or(|confirmation| confirmation.resend_document);
        if !send {
            return Ok(None);
        }
        Bytes::new(self.order.clone()).map(Some).map_err(|_| invalid("order"))
    }

    /// "Link KID/wAI" and its "Versionsnummer".
    fn kid_elements(&self) -> Result<(Option<Txt<2048>>, Option<An<99>>), Error> {
        let Some((link, version)) = &self.kid else {
            return Ok((None, None));
        };
        let link = Txt::new(link).map_err(|_| invalid("kid_link"))?;
        let version = An::new(version).map_err(|_| invalid("kid_version"))?;
        Ok((Some(link), Some(version)))
    }
}

fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}
