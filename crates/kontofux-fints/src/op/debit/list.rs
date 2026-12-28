//! Listing the pending direct debits of an account: single debits (`HKDBS`,
//! B2B `HKBBS`) [Messages C.10.2.5.4.5, C.10.2.5.4.6, C.10.2.6.2.4,
//! C.10.2.6.2.5] and batches (`HKDMB`, B2B `HKBMB`) [Messages C.10.3.2.2.4,
//! C.10.3.3.2.3], paged like any transaction with a touchdown point
//! [Formals B.6.3].

use super::DebitScheme;
use super::listed::{self, ScheduledDebit, ScheduledDebitBatch};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::payment::{self, PainMessage};
use crate::sealed;
use crate::types::{AccountRef, Date, SegmentId, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::business::debit::list::{
    HibbssV1, HibbssV2, HibmbsV1, HidbssV1, HidbssV2, HidmbsV1, Hkbbs, HkbbsV1, HkbbsV2, Hkbmb, HkbmbV1, Hkdbs,
    HkdbsV1, HkdbsV2, Hkdmb, HkdmbV1,
};
use crate::v3::segment::business::standing::SupportedPainMessages;

/// Lists the pending single direct debits of an account (`HKDBS`, or
/// `HKBBS` for B2B): those submitted and not yet collected, each with its
/// document [Messages C.10.2.5.4.5]. The bank may cut the list into pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledDebits {
    account: AccountRef,
    scheme: DebitScheme,
    period: Window,
    touchdown: Option<Touchdown>,
}

impl ScheduledDebits {
    /// The pending SEPA core direct debits of `account`.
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
    /// use kontofux_fints::op::ScheduledDebits;
    ///
    /// let step = access.execute(&credentials, ScheduledDebits::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), scheme: DebitScheme::Core, period: Window::default(), touchdown: None }
    }

    /// Only the debits collected on `date` or later ("Von Datum"). The bank
    /// must allow a period ("Zeitraum möglich" of its parameters);
    /// otherwise the request is refused before sending
    /// ([`NotOffered::NotAllowed`]).
    #[must_use]
    pub fn since(mut self, date: Date) -> Self {
        self.period.from = Some(date);
        self
    }

    /// Only the debits collected on `date` or earlier ("Bis Datum"), under
    /// the same condition as [`Self::since`].
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.period.until = Some(date);
        self
    }

    /// The period asked for: first and last collection date, if limited.
    pub fn period(&self) -> (Option<Date>, Option<Date>) {
        (self.period.from, self.period.until)
    }

    /// The pending B2B direct debits instead (`HKBBS`).
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.scheme = DebitScheme::B2b;
        self
    }

    /// The account asked about.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The scheme asked about.
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for ScheduledDebits {}

impl Operation for ScheduledDebits {
    type Output = Vec<ScheduledDebit>;
    const KIND: OperationKind = OperationKind::ScheduledDebits;

    /// `HKDBS` or `HKBBS` for the account, naming the pain.008 schemas the
    /// client reads ("Unterstützte SEPA pain messages": those of the
    /// transaction's parameters, version 2, or of `HISPAS`), the period
    /// asked for (only where "Zeitraum möglich" = J, [Messages D]), no
    /// limit, and the touchdown point of the page before. Reading, not an
    /// order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let (version, own, segment) = match self.scheme {
            DebitScheme::Core => {
                let own = cx.parameters::<HidbssV2>().map(|hidbss| hidbss.parameters.formats);
                (cx.version::<Hkdbs>()?, own, Hkdbs::ID)
            }
            DebitScheme::B2b => {
                let own = cx.parameters::<HibbssV2>().map(|hibbss| hibbss.parameters.formats);
                (cx.version::<Hkbbs>()?, own, Hkbbs::ID)
            }
        };
        cx.permitted(&self.account, segment)?;
        let period_allowed = match (self.scheme, version) {
            (DebitScheme::Core, 1) => cx.parameters::<HidbssV1>().map(|p| p.parameters.period_allowed),
            (DebitScheme::Core, _) => cx.parameters::<HidbssV2>().map(|p| p.parameters.period_allowed),
            (DebitScheme::B2b, 1) => cx.parameters::<HibbssV1>().map(|p| p.parameters.period_allowed),
            (DebitScheme::B2b, _) => cx.parameters::<HibbssV2>().map(|p| p.parameters.period_allowed),
        };
        let Window { from, until } = self.period.checked(segment, period_allowed)?;
        let own = if version == 1 { Vec::new() } else { own.unwrap_or_default() };
        let formats = payment::accepted_schemas(&own, cx, PainMessage::DirectDebit);
        if formats.is_empty() {
            let what = "listing direct debits without a direct debit schema";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment, what }));
        }
        let (account, formats, touchdown) =
            (kti(&self.account, cx)?, SupportedPainMessages(formats), self.touchdown.clone());
        let plan = Plan::new(segment);
        Ok(match (self.scheme, version) {
            (DebitScheme::Core, 1) => {
                plan.segment(HkdbsV1 { account, formats, from, until, max_entries: None, touchdown })
            }
            (DebitScheme::Core, _) => {
                plan.segment(HkdbsV2 { account, formats, from, until, max_entries: None, touchdown })
            }
            (DebitScheme::B2b, 1) => {
                plan.segment(HkbbsV1 { account, formats, from, until, max_entries: None, touchdown })
            }
            (DebitScheme::B2b, _) => {
                plan.segment(HkbbsV2 { account, formats, from, until, max_entries: None, touchdown })
            }
        })
    }

    /// One `HIDBS`/`HIBBS` per pending debit; none (return code 3010) is an
    /// empty list. A debit the library cannot represent (an account without
    /// IBAN or national number) is left out.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ScheduledDebit>, Error> {
        listed::debits(answer)
    }
}

paged_by_touchdown!(ScheduledDebits);

/// Lists the pending batches of direct debits of an account (`HKDMB`, or
/// `HKBMB` for B2B): their totals, not their debits ("Aufgrund des
/// Datenvolumens ist der Abruf der Einzelaufträge nicht möglich",
/// [Messages C.10.3.2.2.4]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebitBatches {
    account: AccountRef,
    scheme: DebitScheme,
    period: Window,
    touchdown: Option<Touchdown>,
}

impl DebitBatches {
    /// The pending batches of SEPA core direct debits of `account`.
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
    /// use kontofux_fints::op::DebitBatches;
    ///
    /// let step = access.execute(&credentials, DebitBatches::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), scheme: DebitScheme::Core, period: Window::default(), touchdown: None }
    }

    /// Only the batches collected on `date` or later, where the bank allows
    /// a period (as [`ScheduledDebits::since`]).
    #[must_use]
    pub fn since(mut self, date: Date) -> Self {
        self.period.from = Some(date);
        self
    }

    /// Only the batches collected on `date` or earlier, where the bank
    /// allows a period.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.period.until = Some(date);
        self
    }

    /// The period asked for: first and last collection date, if limited.
    pub fn period(&self) -> (Option<Date>, Option<Date>) {
        (self.period.from, self.period.until)
    }

    /// The pending B2B batches instead (`HKBMB`).
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.scheme = DebitScheme::B2b;
        self
    }

    /// The account asked about.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The scheme asked about.
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for DebitBatches {}

impl Operation for DebitBatches {
    type Output = Vec<ScheduledDebitBatch>;
    const KIND: OperationKind = OperationKind::DebitBatches;

    /// `HKDMB` or `HKBMB` for the account, the period asked for (where the
    /// bank allows one), no limit, and the touchdown point of the page
    /// before. Reading, not an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let (segment, period_allowed) = match self.scheme {
            DebitScheme::Core => (
                cx.version::<Hkdmb>().map(|_| Hkdmb::ID)?,
                cx.parameters::<HidmbsV1>().map(|p| p.parameters.period_allowed),
            ),
            DebitScheme::B2b => (
                cx.version::<Hkbmb>().map(|_| Hkbmb::ID)?,
                cx.parameters::<HibmbsV1>().map(|p| p.parameters.period_allowed),
            ),
        };
        cx.permitted(&self.account, segment)?;
        let Window { from, until } = self.period.checked(segment, period_allowed)?;
        let (account, touchdown) = (kti(&self.account, cx)?, self.touchdown.clone());
        let plan = Plan::new(segment);
        Ok(match self.scheme {
            DebitScheme::Core => plan.segment(HkdmbV1 { account, from, until, max_entries: None, touchdown }),
            DebitScheme::B2b => plan.segment(HkbmbV1 { account, from, until, max_entries: None, touchdown }),
        })
    }

    /// One `HIDMB`/`HIBMB` per pending batch; none (return code 3010) is
    /// an empty list.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ScheduledDebitBatch>, Error> {
        listed::batches(answer)
    }
}

paged_by_touchdown!(DebitBatches);

/// The collection dates a list is limited to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Window {
    pub(super) from: Option<Date>,
    pub(super) until: Option<Date>,
}

impl Window {
    /// The period to send: refused before sending where the bank does not
    /// allow one ("Von Datum", "Bis Datum": O if "Zeitraum möglich" = J, N
    /// otherwise [Messages D]) or where it ends before it starts.
    pub(super) fn checked(self, segment: SegmentId, allowed: Option<bool>) -> Result<Self, Error> {
        if self == Self::default() {
            return Ok(self);
        }
        if allowed != Some(true) {
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment, what: "a period" }));
        }
        if let (Some(from), Some(until)) = (self.from, self.until) {
            if until < from {
                return Err(Error::NotOffered(NotOffered::NotAllowed {
                    segment,
                    what: "a period that ends before it starts",
                }));
            }
        }
        Ok(self)
    }
}
