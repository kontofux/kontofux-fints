//! What moved in a depot: `HKWDU` [Messages C.4.3.2], paged by touchdown
//! points [Formals B.6.3].

use super::ReferenceKind;
use super::depot::joined;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::op::address::{ktv, national};
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, Date, InvalidValue, Touchdown, check_an};
use crate::v3::segment::business::securities::SecurityReference;
use crate::v3::segment::business::securities::turnovers::{HiwduV4, HiwduV5, Hkwdu, HkwduV4, HkwduV5};
use crate::v3::segment::element::An;
use crate::v3::segment::{EncodeError, Family};

/// A security, as a request names it ("Wertpapierreferenz" [Messages D]).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecurityRef {
    kind: ReferenceKind,
    code: String,
}

impl SecurityRef {
    /// "Wertpapiercode" is `an ..30` [Messages D].
    const MAX: usize = 30;

    fn new(kind: ReferenceKind, code: &str) -> Result<Self, InvalidValue> {
        check_an("security code", code, Self::MAX)?;
        Ok(Self { kind, code: code.to_owned() })
    }

    /// A security by its ISIN.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn isin(isin: &str) -> Result<Self, InvalidValue> {
        Self::new(ReferenceKind::Isin, isin)
    }

    /// A security by its WKN.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn wkn(wkn: &str) -> Result<Self, InvalidValue> {
        Self::new(ReferenceKind::Wkn, wkn)
    }

    /// A security by a reference of the bank's own.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn bank_internal(reference: &str) -> Result<Self, InvalidValue> {
        Self::new(ReferenceKind::BankInternal, reference)
    }

    /// An index by its name.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn index(name: &str) -> Result<Self, InvalidValue> {
        Self::new(ReferenceKind::IndexName, name)
    }

    /// How the security is named.
    pub fn kind(&self) -> ReferenceKind {
        self.kind
    }

    /// The code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// "Wertpapierreferenz" as the segment carries it.
    fn to_element(&self) -> Result<SecurityReference, Error> {
        let code = An::new(&self.code).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "security" }))?;
        Ok(SecurityReference { kind: self.kind, code })
    }
}

/// Asks for what moved in a depot (`HKWDU`): an MT 536 statement of
/// transactions. Purchases and sales are only part of it: transfers, free
/// shares and capital measures move a depot too [Messages C.4.3.2].
///
/// Like [`DepotStatement`](super::DepotStatement), the pages carry
/// fragments of one document, to be joined before reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepotTransactions {
    depot: AccountRef,
    from: Option<Date>,
    to: Option<Date>,
    security: Option<SecurityRef>,
    touchdown: Option<Touchdown>,
}

impl DepotTransactions {
    /// The transactions of `depot`, for the longest period the bank offers
    /// unless narrowed.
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
    /// use kontofux_fints::op::DepotTransactions;
    ///
    /// let step = access.execute(&credentials, DepotTransactions::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(depot: impl Into<AccountRef>) -> Self {
        Self { depot: depot.into(), from: None, to: None, security: None, touchdown: None }
    }

    /// Only transactions from this date on.
    #[must_use]
    pub fn since(mut self, date: Date) -> Self {
        self.from = Some(date);
        self
    }

    /// Only transactions up to and including this date.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.to = Some(date);
        self
    }

    /// Only transactions in this security.
    #[must_use]
    pub fn in_security(mut self, security: SecurityRef) -> Self {
        self.security = Some(security);
        self
    }

    /// The depot asked about.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// The period asked for: first and last date, each optional.
    pub fn period(&self) -> (Option<Date>, Option<Date>) {
        (self.from, self.to)
    }

    /// The security asked about, if any.
    pub fn security(&self) -> Option<&SecurityRef> {
        self.security.as_ref()
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for DepotTransactions {}

impl Operation for DepotTransactions {
    type Output = DepotTransactionsPage;
    const KIND: OperationKind = OperationKind::DepotTransactions;

    /// `HKWDU` 4 or 5 (the highest both sides support; HBCI 2.2 VII.4.3.2,
    /// Messages C.4.3.2) for the one depot ("Alle Depots" `N`), with the period, the
    /// security and the touchdown point of the page before; no "Maximale
    /// Anzahl Einträge". Refused before sending if the bank does not offer
    /// it, the UPD do not permit it for the depot, or the period ends
    /// before it starts ([`Error::Invalid`]).
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkwdu>()?;
        cx.permitted(&self.depot, Hkwdu::ID)?;
        crate::op::check_period(self.from, self.to)?;
        let security = self.security.as_ref().map(SecurityRef::to_element).transpose()?;
        let request = HkwduV5 {
            depot: ktv(&national(&self.depot, cx))?,
            all_depots: false,
            security,
            from: self.from,
            to: self.to,
            max_entries: None,
            touchdown: self.touchdown.clone(),
        };
        let plan = Plan::new(Hkwdu::ID);
        Ok(if version == 4 { plan.segment(HkwduV4::from(request)) } else { plan.segment(request) })
    }

    /// The MT 536 of `HIWDU` (of all of them, in order); an empty page
    /// without it (return code 3010).
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<DepotTransactionsPage, Error> {
        let mut fragments: Vec<_> = answer.responses::<HiwduV5>()?.into_iter().map(|hiwdu| hiwdu.turnovers).collect();
        fragments.extend(answer.responses::<HiwduV4>()?.into_iter().map(|hiwdu| hiwdu.turnovers));
        let transactions = joined(PayloadFormat::Mt536, fragments);
        Ok(DepotTransactionsPage::new(transactions))
    }
}

paged_by_touchdown!(DepotTransactions);

/// One answer to a [`DepotTransactions`] request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DepotTransactionsPage {
    /// A fragment of the MT 536 document
    /// ([`PayloadFormat::Mt536`]);
    /// `None` when nothing moved (3010).
    pub transactions: Option<Payload>,
}

impl DepotTransactionsPage {
    /// A page as the engine reads it from the bank's answer.
    pub fn new(transactions: Option<Payload>) -> Self {
        Self { transactions }
    }
}
