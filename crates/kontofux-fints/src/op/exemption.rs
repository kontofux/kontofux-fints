//! The user's exemption orders ("Freistellungsaufträge") [Messages C.9.1]:
//! the list (`HKFRD`), and submitting (`HKFRA`), changing (`HKFRN`) and
//! deleting (`HKFRL`) one.
//!
//! An exemption order holds for all accounts of the user at the bank, not
//! for one, so the operations are checked against everything the user
//! parameter data permit the user.

use std::fmt;

use super::address::{kik, national};
use super::payment;
use super::receipt::OrderReceipt;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::sealed;
use crate::state::bank_code;
use crate::types::{AccountRef, Amount, BankCode, Currency, Date, OrderId, OrderRef, SegmentId, Touchdown};
use crate::v3::segment::business::exemption::{
    ExemptionKindCode, HifraV1, HifrdV2, HifrdV3, HifrdV4, HifrdsV4, Hkfra, HkfraV1, Hkfrd, HkfrdV2, HkfrdV3, HkfrdV4,
    Hkfrl, HkfrlV1, Hkfrn, HkfrnV1, Institution, MaritalStatusCode,
};
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::group::{Btg, Kik, Ktv};
use crate::v3::segment::{EncodeError, Family, Segment};

/// Lists the exemption orders the bank holds (`HKFRD`), and with version 4
/// the certificates of the tax office, too. The bank may cut the list into
/// pages. Versions 2 and 3 cannot ask for the next one: such a reply is
/// [`Incomplete::CutWithoutContinuation`](crate::feedback::Incomplete), and
/// asking for fewer years ([`ExemptionOrders::in_years`]) may bring the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExemptionOrders {
    years: Vec<u16>,
    touchdown: Option<Touchdown>,
}

impl ExemptionOrders {
    /// Those of every year the bank keeps.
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
    /// use kontofux_fints::op::ExemptionOrders;
    ///
    /// let step = access.execute(&credentials, ExemptionOrders::all().in_years([2026, 2027]))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn all() -> Self {
        Self { years: Vec::new(), touchdown: None }
    }

    /// Only those valid in these years, at most 9; none means every year.
    #[must_use]
    pub fn in_years(mut self, years: impl IntoIterator<Item = u16>) -> Self {
        self.years = years.into_iter().collect();
        self
    }

    /// The years asked for; empty for every year.
    pub fn years(&self) -> &[u16] {
        &self.years
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for ExemptionOrders {}

impl Operation for ExemptionOrders {
    type Output = Vec<ExemptionOrder>;
    const KIND: OperationKind = OperationKind::ExemptionOrders;

    /// `HKFRD` for the years, without naming an account; with "Alle
    /// Institute" where the bank answers for several and lets one ask for
    /// all. Reading, not an order. Versions 2 and 3 have no field for a
    /// touchdown point, and no reply in them names one.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkfrd>()?;
        cx.permitted_to_user(Hkfrd::ID)?;
        let year = |year: &u16| match year {
            1000..=9999 => Num::new(u64::from(*year)).map_err(|_| invalid("years")),
            _ => Err(invalid("years")),
        };
        let years = self.years.iter().map(year).collect::<Result<Vec<_>, _>>()?;
        if years.len() > 9 {
            return Err(invalid("years"));
        }
        let touchdown = self.touchdown.clone();
        if version < 4 && touchdown.is_some() {
            let what = "continuing a cut list of exemption orders";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkfrd::ID, what }));
        }
        let all = |parameters: HifrdsV4| parameters.parameters.all_institutions_allowed.then_some(true);
        let plan = Plan::new(Hkfrd::ID);
        Ok(match version {
            2 => plan.segment(HkfrdV2 { bank: None, account_number: None, years }),
            3 => plan.segment(HkfrdV3 { bank: None, account_number: None, years }),
            _ => plan.segment(HkfrdV4 {
                bank: None,
                institution: None,
                all_institutions: cx.parameters::<HifrdsV4>().and_then(all),
                account_number: None,
                max_entries: None,
                years,
                touchdown,
            }),
        })
    }

    /// One `HIFRD` per year, or several where the order changed within the
    /// year; return code 3010 without one is an empty list, an answer with
    /// neither is
    /// [`MissingSegment`](crate::error::ProtocolError::MissingSegment). An
    /// entry of a kind the library does not know, or that names an account
    /// it cannot represent, is left out and the reply marked incomplete; so
    /// is one the bank cut in a version that cannot continue it.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ExemptionOrder>, Error> {
        let institutions =
            answer.parameters::<HifrdsV4>().map(|hifrds| hifrds.parameters.institutions).unwrap_or_default();
        let mut read: Vec<Option<ExemptionOrder>> = Vec::new();
        read.extend(
            answer.responses::<HifrdV2>()?.into_iter().map(|hifrd| ExemptionOrder::from_v2(hifrd, &institutions)),
        );
        read.extend(
            answer.responses::<HifrdV3>()?.into_iter().map(|hifrd| ExemptionOrder::from_v3(hifrd, &institutions)),
        );
        if !read.is_empty() {
            answer.cannot_continue();
        }
        read.extend(
            answer.responses::<HifrdV4>()?.into_iter().map(|hifrd| ExemptionOrder::from_v4(hifrd, &institutions)),
        );
        if read.is_empty() {
            answer.states_none(HifrdV4::ID)?;
        }
        let count = read.len();
        let listed: Vec<_> = read.into_iter().flatten().collect();
        answer.left_out(HifrdV4::ID, count.saturating_sub(listed.len()));
        Ok(listed)
    }
}

paged_by_touchdown!(ExemptionOrders);

/// The marital status an exemption order is given for ("Familienstand
/// Freistellungsauftrag" [Messages D]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MaritalStatus {
    /// Single ("ledig").
    Single,
    /// Married, assessed together ("gemeinsame steuerliche Veranlagung"):
    /// the order is a joint one and needs the partner's agreement.
    MarriedJointly,
    /// Married, assessed separately.
    MarriedSeparately,
    /// Divorced.
    Divorced,
    /// Permanently separated ("dauernd getrennt lebend").
    Separated,
    /// Widowed.
    Widowed,
}

impl MaritalStatus {
    /// Whether the order is a joint one of both partners.
    pub fn is_joint(self) -> bool {
        self == Self::MarriedJointly
    }

    fn of(code: MaritalStatusCode) -> Option<Self> {
        Some(match code {
            MaritalStatusCode::Single => Self::Single,
            MaritalStatusCode::MarriedJointly => Self::MarriedJointly,
            MaritalStatusCode::MarriedSeparately => Self::MarriedSeparately,
            MaritalStatusCode::Divorced => Self::Divorced,
            MaritalStatusCode::Separated => Self::Separated,
            MaritalStatusCode::Widowed => Self::Widowed,
            MaritalStatusCode::Other(_) => return None,
        })
    }

    fn code(self) -> MaritalStatusCode {
        match self {
            Self::Single => MaritalStatusCode::Single,
            Self::MarriedJointly => MaritalStatusCode::MarriedJointly,
            Self::MarriedSeparately => MaritalStatusCode::MarriedSeparately,
            Self::Divorced => MaritalStatusCode::Divorced,
            Self::Separated => MaritalStatusCode::Separated,
            Self::Widowed => MaritalStatusCode::Widowed,
        }
    }
}

/// What an entry of the list is ("Kennzeichen FSA/NV" [Messages D]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ExemptionKind {
    /// An exemption order ("Freistellungsauftrag") of the customer.
    Order,
    /// A certificate of the tax office ("NV-Bescheinigung"): all income is
    /// paid without tax. It cannot be changed or deleted by FinTS.
    Certificate,
}

/// The accounts an entry of the list names, which means opposite things
/// depending on the version of the bank's answer. The bank need not name
/// any: an empty list says nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExemptionAccounts {
    /// The order applies to these accounts.
    AppliesTo(Vec<AccountRef>),
    /// The order does **not** apply to these accounts.
    ExceptFor(Vec<AccountRef>),
}

impl ExemptionAccounts {
    /// Whether the bank named no account.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::AppliesTo(accounts) | Self::ExceptFor(accounts) => accounts.is_empty(),
        }
    }
}

/// An exemption order as the bank lists it (`HIFRD`), for one period: one
/// that holds for several years is listed once for each, one that changed
/// within a year several times.
///
/// **It counts only for the login that listed it.** The entry does not know
/// which one that was, and banks may count their ids `1`, `2`: used with
/// another login it changes or deletes whatever that login has under the
/// id. An application with several logins keeps the entries apart.
#[derive(Clone, PartialEq, Eq)]
pub struct ExemptionOrder {
    kind: ExemptionKind,
    bank: Option<BankCode>,
    /// See [`ExemptionOrder::bank_is_unclear`].
    bank_unclear: bool,
    institution: Option<String>,
    valid_from: Date,
    valid_to: Option<Date>,
    amount: Option<Amount>,
    marital_status: Option<MaritalStatus>,
    remaining: Option<Amount>,
    used: Option<Amount>,
    tax_office_number: Option<String>,
    submitted: Option<Date>,
    id: Option<OrderId>,
    accounts: ExemptionAccounts,
}

impl ExemptionOrder {
    /// An exemption order the application kept, for the login that listed it
    /// ([`ExemptionOrder`]): the bank's id, from when it
    /// is valid, and its amount. List the orders before changing or deleting
    /// one ("Vor der Änderung sollte eine Abholung des aktuellen Bestandes
    /// beim Kreditinstitut … erfolgen" [Messages C.9.1.3]).
    pub fn new(id: OrderId, valid_from: Date, amount: Amount) -> Self {
        Self {
            kind: ExemptionKind::Order,
            bank: None,
            bank_unclear: false,
            institution: None,
            valid_from,
            valid_to: None,
            amount: Some(amount),
            marital_status: None,
            remaining: None,
            used: None,
            tax_office_number: None,
            submitted: None,
            id: Some(id),
            accounts: ExemptionAccounts::ExceptFor(Vec::new()),
        }
    }

    /// The order with the bank it is held at.
    #[must_use]
    pub fn at_bank(mut self, bank: BankCode) -> Self {
        self.bank = Some(bank);
        self.bank_unclear = false;
        self
    }

    /// The order with its last day.
    #[must_use]
    pub fn with_valid_to(mut self, date: Date) -> Self {
        self.valid_to = Some(date);
        self
    }

    /// The order with the marital status it was given for: a bank need not
    /// list it, but wants to be told it to delete the order.
    #[must_use]
    pub fn with_marital_status(mut self, status: MaritalStatus) -> Self {
        self.marital_status = Some(status);
        self
    }

    /// The order with the date it was submitted on.
    #[must_use]
    pub fn with_submitted(mut self, date: Date) -> Self {
        self.submitted = Some(date);
        self
    }

    /// An order of the customer or a certificate of the tax office.
    pub fn kind(&self) -> ExemptionKind {
        self.kind
    }

    /// The bank it is held at, where the answer names one.
    pub fn bank(&self) -> Option<&BankCode> {
        self.bank.as_ref()
    }

    /// Whether the bank answers for several institutions and did not say, in
    /// a way the library can read, at which one this order is held. Such an
    /// order cannot be changed or deleted by FinTS: the request would go to
    /// the user's own bank, where the id may be another order's.
    pub fn bank_is_unclear(&self) -> bool {
        self.bank_unclear
    }

    /// The name of the institution ("Institutsname"), where the bank
    /// answers for several; its number if the bank did not name it.
    pub fn institution(&self) -> Option<&str> {
        self.institution.as_deref()
    }

    /// Its first day.
    pub fn valid_from(&self) -> Date {
        self.valid_from
    }

    /// Its last day; `None`: until it is revoked.
    pub fn valid_to(&self) -> Option<Date> {
        self.valid_to
    }

    /// The amount per year that is free of tax ("Freistellungsbetrag");
    /// `None` for a certificate, or where the bank names none.
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }

    /// The marital status it was given for, where the bank names it.
    pub fn marital_status(&self) -> Option<MaritalStatus> {
        self.marital_status
    }

    /// What is left of the amount in the year ("Restfreistellungsbetrag").
    pub fn remaining(&self) -> Option<Amount> {
        self.remaining
    }

    /// What was used of it ("Inanspruchnahme"). A new amount cannot be
    /// lower than this.
    pub fn used(&self) -> Option<Amount> {
        self.used
    }

    /// The tax office's number of the certificate ("Ordnungsnummer").
    pub fn tax_office_number(&self) -> Option<&str> {
        self.tax_office_number.as_deref()
    }

    /// When it was submitted.
    pub fn submitted(&self) -> Option<Date> {
        self.submitted
    }

    /// The bank's id ("Auftragsidentifikation"). Without one the order
    /// cannot be changed or deleted by FinTS.
    pub fn id(&self) -> Option<&OrderId> {
        self.id.as_ref()
    }

    /// The accounts the bank names with it.
    pub fn accounts(&self) -> &ExemptionAccounts {
        &self.accounts
    }

    fn from_v2(hifrd: HifrdV2, institutions: &[Institution]) -> Option<Self> {
        Some(Self {
            kind: ExemptionKind::Order,
            bank: hifrd.bank.as_ref().and_then(bank_code),
            bank_unclear: bank_unclear(hifrd.bank.as_ref(), false, institutions),
            institution: None,
            valid_from: hifrd.valid_from,
            valid_to: hifrd.valid_to,
            amount: Some(amount(hifrd.amount)),
            marital_status: None,
            remaining: hifrd.remaining.map(amount),
            used: None,
            tax_office_number: None,
            submitted: hifrd.submitted,
            id: None,
            accounts: ExemptionAccounts::AppliesTo(accounts(&hifrd.accounts)?),
        })
    }

    fn from_v3(hifrd: HifrdV3, institutions: &[Institution]) -> Option<Self> {
        Some(Self {
            kind: ExemptionKind::Order,
            bank: hifrd.bank.as_ref().and_then(bank_code),
            bank_unclear: bank_unclear(hifrd.bank.as_ref(), false, institutions),
            institution: None,
            valid_from: hifrd.valid_from,
            valid_to: hifrd.valid_to,
            amount: Some(amount(hifrd.amount)),
            marital_status: hifrd.marital_status.and_then(MaritalStatus::of),
            remaining: hifrd.remaining.map(amount),
            used: hifrd.used.map(amount),
            tax_office_number: None,
            submitted: hifrd.submitted,
            id: hifrd.order_id.map(|id| OrderId::from_wire(id.as_str().to_owned())),
            accounts: ExemptionAccounts::ExceptFor(accounts(&hifrd.accounts)?),
        })
    }

    fn from_v4(hifrd: HifrdV4, institutions: &[Institution]) -> Option<Self> {
        let kind = match hifrd.kind {
            ExemptionKindCode::Order => ExemptionKind::Order,
            ExemptionKindCode::Certificate => ExemptionKind::Certificate,
            ExemptionKindCode::Other(_) => return None,
        };
        let institution = hifrd.institution.map(|id| match institutions.iter().find(|listed| listed.id == id) {
            Some(listed) => listed.name.as_str().to_owned(),
            None => id.get().to_string(),
        });
        Some(Self {
            kind,
            bank: hifrd.bank.as_ref().and_then(bank_code),
            bank_unclear: bank_unclear(hifrd.bank.as_ref(), hifrd.institution.is_some(), institutions),
            institution,
            valid_from: hifrd.valid_from,
            valid_to: hifrd.valid_to,
            amount: hifrd.amount.map(amount),
            marital_status: hifrd.marital_status.and_then(MaritalStatus::of),
            remaining: hifrd.remaining.map(amount),
            used: hifrd.used.map(amount),
            tax_office_number: hifrd.tax_office_number.map(|number| number.as_str().trim().to_owned()),
            submitted: hifrd.submitted,
            id: hifrd.order_id.map(|id| OrderId::from_wire(id.as_str().to_owned())),
            accounts: ExemptionAccounts::ExceptFor(accounts(&hifrd.accounts)?),
        })
    }
}

impl fmt::Debug for ExemptionOrder {
    /// Nothing of it: all of it is the user's tax data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExemptionOrder").finish_non_exhaustive()
    }
}

/// What the user declares with an exemption order.
#[derive(Clone, PartialEq, Eq)]
pub struct ExemptionOrderDetails {
    amount: Amount,
    valid_from: Date,
    valid_to: Option<Date>,
    marital_status: MaritalStatus,
    partner_consent: bool,
}

impl ExemptionOrderDetails {
    /// An order over `amount` (euro, a year) from `valid_from` until it is
    /// revoked, given for `marital_status`.
    ///
    /// The library checks no legal limit: the saver's allowance and the
    /// days an order may begin and end on change with the law, and the
    /// bank refuses what does not fit.
    pub fn new(amount: Amount, valid_from: Date, marital_status: MaritalStatus) -> Self {
        Self { amount, valid_from, valid_to: None, marital_status, partner_consent: false }
    }

    /// Ends the order on `date` instead of when it is revoked.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.valid_to = Some(date);
        self
    }

    /// States that the user acts with the partner's agreement
    /// ("Einverständnis des Partners"), which a joint order needs. **Only
    /// from a control the user actively set** ("Dem Kunden muss zur Eingabe
    /// ein Feld zur Aktivierung vorgegeben werden" [Messages C.9.1.2]),
    /// never by default. An order for another marital status says nothing
    /// of a partner, so it changes nothing there.
    #[must_use]
    pub fn with_partner_consent(mut self) -> Self {
        self.partner_consent = self.marital_status.is_joint();
        self
    }

    /// The amount per year.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// The first day.
    pub fn valid_from(&self) -> Date {
        self.valid_from
    }

    /// The last day; `None`: until revoked.
    pub fn valid_to(&self) -> Option<Date> {
        self.valid_to
    }

    /// The marital status it is given for.
    pub fn marital_status(&self) -> MaritalStatus {
        self.marital_status
    }

    /// Whether the order says that the partner agrees.
    pub fn partner_consent(&self) -> bool {
        self.partner_consent
    }

    /// Refuses before sending an amount that is negative, not in euro or
    /// has a fraction of a cent, and an end before the beginning.
    fn check(&self) -> Result<(), Error> {
        let Amount { value, currency } = self.amount;
        if value.is_negative() || value.to_minor_units(2).is_none() || currency != Currency::EUR {
            return Err(invalid("amount"));
        }
        match self.valid_to {
            Some(valid_to) if valid_to < self.valid_from => Err(invalid("valid_to")),
            _ => Ok(()),
        }
    }
}

impl fmt::Debug for ExemptionOrderDetails {
    /// Nothing of it: all of it is the user's tax data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExemptionOrderDetails").finish_non_exhaustive()
    }
}

/// Submits an exemption order (`HKFRA`) for all accounts of the user at the
/// bank.
///
/// An order: after an unclear answer it is in doubt and not sent again. The
/// receipt names the bank's id, if the bank returns one; otherwise the list
/// does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateExemptionOrder {
    account: AccountRef,
    details: ExemptionOrderDetails,
    reference: Option<OrderRef>,
}

impl CreateExemptionOrder {
    /// The order `details` describes, at the bank of `account` (`&Account`
    /// or [`AccountRef`]), one of the user's own.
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
    /// use kontofux_fints::op::{CreateExemptionOrder, ExemptionOrderDetails, MaritalStatus};
    /// use kontofux_fints::types::{Amount, Date};
    ///
    /// let from = Date::new(2027, 1, 1)?;
    /// let details = ExemptionOrderDetails::new(Amount::eur("800")?, from, MaritalStatus::Single);
    /// let step = access.execute(&credentials, CreateExemptionOrder::new(account, details))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, details: ExemptionOrderDetails) -> Self {
        Self { account: account.into(), details, reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// What the order says.
    pub fn details(&self) -> &ExemptionOrderDetails {
        &self.details
    }
}

impl sealed::Sealed for CreateExemptionOrder {}

impl Operation for CreateExemptionOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::CreateExemptionOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKFRA` with the bank of the account; an order. A joint order is
    /// refused before sending without the partner's agreement.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkfra>()?;
        cx.permitted_to_user(Hkfra::ID)?;
        let details = &self.details;
        details.check()?;
        let request = HkfraV1 {
            bank: Some(bank_of(None, &self.account, cx)?),
            valid_from: details.valid_from,
            valid_to: details.valid_to,
            amount: payment::btg(details.amount),
            marital_status: details.marital_status.code(),
            partner_consent: consent(details.marital_status, details.partner_consent)?,
        };
        Ok(Plan::new(Hkfra::ID).segment(request))
    }

    /// The receipt with the id of `HIFRA`, if the bank gives one. The
    /// accounts it excludes are in the list.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let id = answer.responses::<HifraV1>()?.into_iter().find_map(|hifra| hifra.order_id);
        Ok(payment::receipt(answer, id.as_ref()))
    }
}

/// Changes an exemption order (`HKFRN`): the bank replaces what it holds
/// under the order's id: the amount, the period and the marital status.
/// Entries of several years with one id are one order. Not every bank
/// offers it; deleting the order and submitting a new one does the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeExemptionOrder {
    account: AccountRef,
    order: ExemptionOrder,
    details: ExemptionOrderDetails,
    reference: Option<OrderRef>,
}

impl ChangeExemptionOrder {
    /// Changes `order`, listed just before, to `details`. `account` as in
    /// [`CreateExemptionOrder::new`].
    pub fn new(account: impl Into<AccountRef>, order: &ExemptionOrder, details: ExemptionOrderDetails) -> Self {
        Self { account: account.into(), order: order.clone(), details, reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The order to change, as it was listed.
    pub fn order(&self) -> &ExemptionOrder {
        &self.order
    }

    /// What it becomes.
    pub fn details(&self) -> &ExemptionOrderDetails {
        &self.details
    }
}

impl sealed::Sealed for ChangeExemptionOrder {}

impl Operation for ChangeExemptionOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ChangeExemptionOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKFRN` with the id and all of the new details; an order. The date
    /// of submission is the bank's to set. A joint order is refused before
    /// sending without the partner's agreement.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkfrn>()?;
        cx.permitted_to_user(Hkfrn::ID)?;
        let Self { order, details, .. } = self;
        let id = changeable(order, Hkfrn::ID)?;
        details.check()?;
        let request = HkfrnV1 {
            bank: bank_of(Some(order), &self.account, cx)?,
            valid_from: Some(details.valid_from),
            valid_to: details.valid_to,
            amount: Some(payment::btg(details.amount)),
            submitted: None,
            marital_status: details.marital_status.code(),
            partner_consent: consent(details.marital_status, details.partner_consent)?,
            order_id: id.clone(),
        };
        Ok(Plan::new(Hkfrn::ID).segment(request).acting_on(id.as_str()))
    }

    /// No data segment answers: the receipt names the order's id.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(of_order(answer))
    }
}

/// Deletes an exemption order (`HKFRL`): the bank withholds tax on
/// investment income from then on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteExemptionOrder {
    account: AccountRef,
    order: ExemptionOrder,
    partner_consent: bool,
    reference: Option<OrderRef>,
}

impl DeleteExemptionOrder {
    /// Deletes `order`, listed just before. `account` as in
    /// [`CreateExemptionOrder::new`]. The bank wants to be told the marital
    /// status the order was given for: where it did not list it, take it
    /// from the user ([`ExemptionOrder::with_marital_status`]).
    pub fn new(account: impl Into<AccountRef>, order: &ExemptionOrder) -> Self {
        Self { account: account.into(), order: order.clone(), partner_consent: false, reference: None }
    }

    /// States that the user acts with the partner's agreement, as
    /// [`ExemptionOrderDetails::with_partner_consent`].
    #[must_use]
    pub fn with_partner_consent(mut self) -> Self {
        self.partner_consent = self.order.marital_status.is_some_and(MaritalStatus::is_joint);
        self
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The order to delete.
    pub fn order(&self) -> &ExemptionOrder {
        &self.order
    }

    /// Whether the order says that the partner agrees.
    pub fn partner_consent(&self) -> bool {
        self.partner_consent
    }
}

impl sealed::Sealed for DeleteExemptionOrder {}

impl Operation for DeleteExemptionOrder {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::DeleteExemptionOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKFRL` with the id and the data of the order as the bank listed
    /// them ("Diese dienen zu Plausibilitätsprüfungen"); an order. Refused
    /// before sending without the marital status, and for a joint order
    /// without the partner's agreement.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkfrl>()?;
        cx.permitted_to_user(Hkfrl::ID)?;
        let order = &self.order;
        let id = changeable(order, Hkfrl::ID)?;
        let status = order.marital_status.ok_or(missing("marital_status"))?;
        let request = HkfrlV1 {
            bank: bank_of(Some(order), &self.account, cx)?,
            valid_from: order.valid_from,
            valid_to: order.valid_to,
            amount: order.amount.map(payment::btg),
            submitted: order.submitted,
            marital_status: status.code(),
            partner_consent: consent(status, self.partner_consent)?,
            order_id: id.clone(),
        };
        Ok(Plan::new(Hkfrl::ID).segment(request).acting_on(id.as_str()))
    }

    /// No data segment answers: the receipt names the order's id.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(of_order(answer))
    }
}

/// "Einverständnis des Partners": `J` for a joint order the partner agrees
/// to, which is refused without; absent for any other.
fn consent(status: MaritalStatus, agreed: bool) -> Result<Option<bool>, Error> {
    match (status.is_joint(), agreed) {
        (true, false) => Err(missing("partner_consent")),
        (true, true) => Ok(Some(true)),
        (false, _) => Ok(None),
    }
}

/// The bank's id of an order that can be changed or deleted: a certificate
/// cannot, nor an order the bank gave no id, nor one that may be held at
/// another institution ([`ExemptionOrder::bank_is_unclear`]).
fn changeable(order: &ExemptionOrder, segment: SegmentId) -> Result<An<99>, Error> {
    if order.kind != ExemptionKind::Order {
        let what = "changing or deleting a certificate of the tax office";
        return Err(Error::NotOffered(NotOffered::NotAllowed { segment, what }));
    }
    if order.bank_unclear {
        let what = "changing or deleting an exemption order without the bank code of its institution";
        return Err(Error::NotOffered(NotOffered::NotAllowed { segment, what }));
    }
    let id = order.id().ok_or(missing("order_id"))?;
    An::new(id.as_str()).map_err(|_| invalid("order_id"))
}

/// Whether an entry with this `kik` leaves open which bank holds it: the
/// `kik` names a bank code the library cannot read, or none although the
/// entry has an institution's number (`institution`) or the bank answers for
/// more than one.
fn bank_unclear(kik: Option<&Kik>, institution: bool, institutions: &[Institution]) -> bool {
    match kik.filter(|kik| kik.code.is_some()) {
        Some(kik) => bank_code(kik).is_none(),
        None => institution || institutions.len() > 1,
    }
}

/// The bank an order goes to: the one the bank listed the order with, else
/// the account's, else that of the access.
fn bank_of(order: Option<&ExemptionOrder>, account: &AccountRef, cx: &PlanCx<'_>) -> Result<Kik, Error> {
    let account = national(account, cx);
    let own = || cx.state().bank().map(|bank| bank.bank());
    let listed = order.and_then(ExemptionOrder::bank);
    let bank = listed.or(account.bank()).or_else(own).ok_or(missing("bank"))?;
    kik(bank)
}

fn amount(btg: Btg) -> Amount {
    Amount { value: btg.value, currency: btg.currency }
}

/// The accounts of an entry, or `None` if one cannot be represented: with
/// an account missing, the entry would say something else.
fn accounts(listed: &[Ktv]) -> Option<Vec<AccountRef>> {
    let account = |ktv: &Ktv| {
        let subaccount = ktv.subaccount.as_ref().map(An::as_str);
        AccountRef::national(ktv.number.as_str(), subaccount, bank_code(&ktv.bank)?).ok()
    };
    listed.iter().map(account).collect()
}

/// The receipt of a change or deletion.
fn of_order(answer: &AnswerCx<'_, '_>) -> OrderReceipt {
    let id = answer.acted_on().and_then(|id| An::new(id).ok());
    payment::receipt(answer, id.as_ref())
}

fn missing(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Missing { field })
}

fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}
