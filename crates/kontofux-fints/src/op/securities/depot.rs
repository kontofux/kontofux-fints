//! The holdings of a depot: `HKWPD` [Messages C.4.3.1], paged by touchdown
//! points [Formals B.6.3].

use super::PriceQuality;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::{ktv, national};
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, Currency, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::business::securities::depot::{HiwpdV5, HiwpdV6, HiwpdsV5, HiwpdsV6, Hkwpd, HkwpdV5, HkwpdV6};
use crate::v3::segment::element::Bytes;

/// Asks for the holdings of a depot (`HKWPD`): an MT 535 statement of
/// holdings, valued where the bank values it.
///
/// The bank may cut the statement anywhere, even inside a field: join the
/// [`DepotStatementPage::holdings`] of all pages in order before reading
/// them ([`Collector`](crate::payload::Collector)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepotStatement {
    depot: AccountRef,
    currency: Option<Currency>,
    price_quality: Option<PriceQuality>,
    touchdown: Option<Touchdown>,
}

impl DepotStatement {
    /// The holdings of `depot` (`&Account` of the user parameter data, or
    /// an [`AccountRef`] with the national depot number).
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
    /// use kontofux_fints::op::DepotStatement;
    ///
    /// let step = access.execute(&credentials, DepotStatement::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(depot: impl Into<AccountRef>) -> Self {
        Self { depot: depot.into(), currency: None, price_quality: None, touchdown: None }
    }

    /// The values in `currency` ("Währung der Depotaufstellung"). Only
    /// where the bank lets the customer choose; otherwise refused before
    /// sending.
    #[must_use]
    pub fn in_currency(mut self, currency: Currency) -> Self {
        self.currency = Some(currency);
        self
    }

    /// Prices of this quality ("Kursqualität", a wish the bank may not
    /// fulfil). Only where the bank lets the customer choose; otherwise
    /// refused before sending.
    #[must_use]
    pub fn price_quality(mut self, quality: PriceQuality) -> Self {
        self.price_quality = Some(quality);
        self
    }

    /// The depot asked about.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// The currency asked for, if any.
    pub fn currency(&self) -> Option<Currency> {
        self.currency
    }

    /// The price quality asked for, if any.
    pub fn requested_price_quality(&self) -> Option<PriceQuality> {
        self.price_quality
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for DepotStatement {}

impl Operation for DepotStatement {
    type Output = DepotStatementPage;
    const KIND: OperationKind = OperationKind::DepotStatement;

    /// `HKWPD` 5 or 6 (the highest both sides support; HBCI 2.2 VII.4.3.1,
    /// Messages C.4.3.1) with the depot as `ktv`, the currency and price quality
    /// asked for, no "Maximale Anzahl Einträge", and the touchdown point of
    /// the page before. Refused before sending if the bank does not offer
    /// the transaction, the UPD do not permit it for the depot, or a
    /// currency or price quality is asked for that the BPD do not let the
    /// customer choose ([`NotOffered::NotAllowed`](crate::error::NotOffered::NotAllowed)).
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkwpd>()?;
        cx.permitted(&self.depot, Hkwpd::ID)?;
        let parameters = match version {
            5 => cx.parameters::<HiwpdsV5>().map(|hiwpds| hiwpds.parameters),
            _ => cx.parameters::<HiwpdsV6>().map(|hiwpds| hiwpds.parameters),
        };
        let not_allowed = |what| Error::NotOffered(NotOffered::NotAllowed { segment: Hkwpd::ID, what });
        if self.currency.is_some() && !parameters.is_some_and(|p| p.currency_selectable) {
            return Err(not_allowed("choosing the currency of the depot statement"));
        }
        if self.price_quality.is_some() && !parameters.is_some_and(|p| p.price_quality_selectable) {
            return Err(not_allowed("choosing the price quality"));
        }
        let request = HkwpdV6 {
            depot: ktv(&national(&self.depot, cx))?,
            currency: self.currency,
            price_quality: self.price_quality,
            max_entries: None,
            touchdown: self.touchdown.clone(),
        };
        let plan = Plan::new(Hkwpd::ID);
        Ok(if version == 5 { plan.segment(HkwpdV5::from(request)) } else { plan.segment(request) })
    }

    /// The MT 535 of `HIWPD` (of all of them, in order, should the bank
    /// send several); an empty page without it (return code 3010).
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<DepotStatementPage, Error> {
        let mut fragments: Vec<_> = answer.responses::<HiwpdV6>()?.into_iter().map(|hiwpd| hiwpd.holdings).collect();
        fragments.extend(answer.responses::<HiwpdV5>()?.into_iter().map(|hiwpd| hiwpd.holdings));
        Ok(DepotStatementPage::new(joined(PayloadFormat::Mt535, fragments)))
    }
}

paged_by_touchdown!(DepotStatement);

/// One answer to a [`DepotStatement`] request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DepotStatementPage {
    /// A fragment of the MT 535 document
    /// ([`PayloadFormat::Mt535`]);
    /// `None` when the bank has no entries (3010).
    pub holdings: Option<Payload>,
}

impl DepotStatementPage {
    /// A page as the engine reads it from the bank's answer.
    pub fn new(holdings: Option<Payload>) -> Self {
        Self { holdings }
    }
}

/// The documents of the answer segments of one page, joined in order;
/// `None` without any.
pub(super) fn joined(format: PayloadFormat, documents: impl IntoIterator<Item = Bytes>) -> Option<Payload> {
    let mut documents = documents.into_iter().peekable();
    documents.peek()?;
    let bytes = documents.flat_map(Bytes::into_bytes).collect();
    Some(Payload::new(format, bytes))
}
