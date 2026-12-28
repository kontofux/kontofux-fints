//! The user's trusted payees ("PSD2 Whitelist") [Messages C.11.4]: the list
//! (`HKPWB`), and adding (`HKPWE`), changing (`HKPWA`) and removing
//! (`HKPWL`) an entry.
//!
//! The list belongs to the user, not to an account, so the operations are
//! checked against everything the user parameter data permit the user; the
//! account they take is named only to a bank that asks for one ("Eigene
//! Kontoverbindung erforderlich").

use std::fmt;

use super::address::kti;
use super::payment;
use super::receipt::OrderReceipt;
use super::standing;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::sealed;
use crate::types::{AccountRef, Bic, Iban, OrderId, OrderRef, SegmentId, Touchdown};
use crate::v3::segment::business::trusted::{
    ChangeEntryParameters, DeleteEntryParameters, EntryId, HipwasV1, HipwasV2, HipwbV1, HipwbV2, HipwbsV1, HipwbsV2,
    HipweV1, HipweV2, HipwesV1, HipwesV2, HipwlsV1, Hkpwa, HkpwaV1, HkpwaV2, Hkpwb, HkpwbV1, HkpwbV2, Hkpwe, HkpweV1,
    HkpweV2, Hkpwl, HkpwlV1, TrustedAccount,
};
use crate::v3::segment::element::An;
use crate::v3::segment::group::Kti;
use crate::v3::segment::{EncodeError, Family, Segment};

/// Lists the payees the user trusts (`HKPWB`). The bank may cut the list
/// into pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedPayees {
    account: AccountRef,
    touchdown: Option<Touchdown>,
}

impl TrustedPayees {
    /// The user's trusted payees. `account` (`&Account` or [`AccountRef`])
    /// is one of the user's own, named only to a bank that asks for one.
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
    /// use kontofux_fints::op::TrustedPayees;
    ///
    /// let step = access.execute(&credentials, TrustedPayees::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), touchdown: None }
    }

    /// The user's own account the request may name.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for TrustedPayees {}

impl Operation for TrustedPayees {
    type Output = Vec<TrustedPayee>;
    const KIND: OperationKind = OperationKind::TrustedPayees;

    /// `HKPWB` without a limit, from the touchdown point of the page
    /// before. Reading, not an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkpwb>()?;
        cx.permitted_to_user(Hkpwb::ID)?;
        let parameters = match version {
            1 => cx.parameters::<HipwbsV1>().map(|hipwbs| hipwbs.parameters),
            _ => cx.parameters::<HipwbsV2>().map(|hipwbs| hipwbs.parameters),
        };
        let account = own_account(&self.account, parameters.map(|list| list.own_account_required), cx)?;
        let touchdown = self.touchdown.clone();
        let plan = Plan::new(Hkpwb::ID);
        Ok(match version {
            1 => plan.segment(HkpwbV1 { account, max_entries: None, touchdown }),
            _ => plan.segment(HkpwbV2 { account, max_entries: None, touchdown }),
        })
    }

    /// One `HIPWB` per entry; return code 3010 without one is an empty
    /// list, an answer with neither is
    /// [`MissingSegment`](crate::error::ProtocolError::MissingSegment).
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<TrustedPayee>, Error> {
        let listed = |id: EntryId, entry_name: Option<An<70>>, name: Option<An<70>>, account: Option<Kti>| {
            let text = |text: An<70>| Some(text.as_str().trim().to_owned()).filter(|text| !text.is_empty());
            TrustedPayee {
                id: OrderId::from_wire(id.as_str().to_owned()),
                entry_name: entry_name.and_then(text),
                name: name.and_then(text),
                account: account.as_ref().and_then(standing::account),
            }
        };
        let first = answer.responses::<HipwbV1>()?.into_iter();
        let mut entries: Vec<_> = first.map(|e| listed(e.id, e.entry_name, e.payee_name, e.payee_account)).collect();
        let second = answer.responses::<HipwbV2>()?.into_iter();
        entries.extend(second.map(|e| listed(e.id, e.entry_name, e.payee_name, e.payee_account)));
        if entries.is_empty() {
            answer.states_none(HipwbV1::ID)?;
        }
        Ok(entries)
    }
}

paged_by_touchdown!(TrustedPayees);

/// A payee the user trusts, as the bank lists it (`HIPWB`).
///
/// **It counts only for the login that listed it.** The entry does not know
/// which one that was, and banks may count their ids `1`, `2`: used with
/// another login it changes or removes whatever that login has under the
/// id. An application with several logins keeps the entries apart.
#[derive(Clone, PartialEq, Eq)]
pub struct TrustedPayee {
    id: OrderId,
    entry_name: Option<String>,
    name: Option<String>,
    account: Option<AccountRef>,
}

impl TrustedPayee {
    /// An entry the application kept by the bank's id, for the login that
    /// listed it ([`TrustedPayee`]). It may have changed since; list the entries before a change ("Vor der Änderung sollte
    /// eine Abholung des aktuellen Bestandes beim Kreditinstitut …
    /// erfolgen" [Messages C.11.4.2.1]).
    pub fn from_id(id: OrderId) -> Self {
        Self { id, entry_name: None, name: None, account: None }
    }

    /// The entry with the user's own name for it.
    #[must_use]
    pub fn with_entry_name(mut self, entry_name: impl Into<String>) -> Self {
        self.entry_name = Some(entry_name.into());
        self
    }

    /// The entry with the payee's name.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The entry with the payee's account.
    #[must_use]
    pub fn with_account(mut self, account: AccountRef) -> Self {
        self.account = Some(account);
        self
    }

    /// The bank's id of the entry ("Technische Kennung").
    pub fn id(&self) -> &OrderId {
        &self.id
    }

    /// The user's own name for the entry ("Name Whitelist-Eintrag").
    pub fn entry_name(&self) -> Option<&str> {
        self.entry_name.as_deref()
    }

    /// The payee's name ("SEPA-Name Begünstigter").
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The payee's account; `None` where the bank names none, or none the
    /// library can represent.
    pub fn account(&self) -> Option<&AccountRef> {
        self.account.as_ref()
    }

    /// Whether the details name another account than the entry: also where
    /// they name a BIC the bank did not list. Details without a BIC claim
    /// nothing of it.
    fn differs_from(&self, iban: &Iban, bic: Option<&Bic>) -> bool {
        let Some(account) = &self.account else { return true };
        account.iban() != Some(iban) || (bic.is_some() && account.bic() != bic)
    }
}

impl fmt::Debug for TrustedPayee {
    /// Without id and names: they are the user's data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrustedPayee").field("account", &self.account).finish_non_exhaustive()
    }
}

/// What the user says of a payee to trust: its name, its account and the
/// user's own name for the entry.
#[derive(Clone, PartialEq, Eq)]
pub struct TrustedPayeeDetails {
    entry_name: Option<String>,
    name: String,
    iban: Iban,
    bic: Option<Bic>,
}

impl TrustedPayeeDetails {
    /// The payee `name` (at most 70 characters) with the account `iban`.
    pub fn new(name: impl Into<String>, iban: Iban) -> Self {
        Self { entry_name: None, name: name.into(), iban, bic: None }
    }

    /// The BIC of the payee's bank, which a bank may need for a user who is
    /// no consumer ("bei Nicht-Verbrauchern auch BIC" [Messages C.11.4.1.1]).
    #[must_use]
    pub fn with_bic(mut self, bic: Bic) -> Self {
        self.bic = Some(bic);
        self
    }

    /// The user's own name for the entry (at most 70 characters; the
    /// payee's name if none is given).
    #[must_use]
    pub fn called(mut self, entry_name: impl Into<String>) -> Self {
        self.entry_name = Some(entry_name.into());
        self
    }

    /// The payee's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name of the entry.
    pub fn entry_name(&self) -> &str {
        self.entry_name.as_deref().unwrap_or(&self.name)
    }

    /// The payee's IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }

    /// The BIC, if given.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    fn account(&self) -> TrustedAccount {
        TrustedAccount { iban: self.iban.clone(), bic: self.bic.clone() }
    }
}

impl fmt::Debug for TrustedPayeeDetails {
    /// Without the names: they are the user's data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrustedPayeeDetails").field("iban", &self.iban).finish_non_exhaustive()
    }
}

/// Adds a payee to the user's trusted payees (`HKPWE`).
///
/// From then on the bank may execute payments to this payee **without
/// asking for a TAN** (PSD2 exempts them from strong customer
/// authentication): show the user the account and say so before.
///
/// An order: after an unclear answer it is in doubt and not sent again.
/// The receipt names the bank's id of the entry, if the bank returns one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddTrustedPayee {
    account: AccountRef,
    details: TrustedPayeeDetails,
    reference: Option<OrderRef>,
}

impl AddTrustedPayee {
    /// Adds the payee `details` describes. `account` as in
    /// [`TrustedPayees::of`].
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
    /// # let iban = fixtures::iban(fixtures::PAYEE_IBAN);
    /// use kontofux_fints::op::{AddTrustedPayee, TrustedPayeeDetails};
    ///
    /// let landlord = TrustedPayeeDetails::new("Erika Musterfrau", iban).called("Rent");
    /// let step = access.execute(&credentials, AddTrustedPayee::new(account, landlord))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, details: TrustedPayeeDetails) -> Self {
        Self { account: account.into(), details, reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The payee to add.
    pub fn details(&self) -> &TrustedPayeeDetails {
        &self.details
    }
}

impl sealed::Sealed for AddTrustedPayee {}

impl Operation for AddTrustedPayee {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::AddTrustedPayee;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKPWE` with both names and the payee's account; an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkpwe>()?;
        cx.permitted_to_user(Hkpwe::ID)?;
        let required = match version {
            1 => cx.parameters::<HipwesV1>().and_then(|hipwes| hipwes.parameters.own_account_required),
            _ => cx.parameters::<HipwesV2>().and_then(|hipwes| hipwes.parameters.own_account_required),
        };
        let account = own_account(&self.account, required, cx)?;
        let entry_name = name(self.details.entry_name(), "entry_name")?;
        let payee_name = name(self.details.name(), "payee_name")?;
        let payee_account = self.details.account();
        let plan = Plan::new(Hkpwe::ID);
        Ok(match version {
            1 => plan.segment(HkpweV1 { account, entry_name, payee_name, payee_account }),
            _ => plan.segment(HkpweV2 { account, entry_name, payee_name, payee_account }),
        })
    }

    /// The receipt with the id of `HIPWE`, if the bank gives one.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        let first = answer.responses::<HipweV1>()?.into_iter().find_map(|hipwe| hipwe.id);
        let id = match first {
            Some(id) => Some(id),
            None => answer.responses::<HipweV2>()?.into_iter().find_map(|hipwe| hipwe.id),
        };
        Ok(payment::receipt(answer, id.as_ref()))
    }
}

/// Changes an entry of the user's trusted payees (`HKPWA`): the bank
/// overwrites what it holds under the entry's id with the new details.
///
/// As with [`AddTrustedPayee`], payments to the new account may then need no
/// TAN. Not every bank offers it, or lets everything be changed
/// ([`Capabilities::trusted_payee_changes`](crate::state::Capabilities::trusted_payee_changes));
/// removing the entry and adding it again does the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeTrustedPayee {
    account: AccountRef,
    entry: TrustedPayee,
    details: TrustedPayeeDetails,
    reference: Option<OrderRef>,
}

impl ChangeTrustedPayee {
    /// Changes `entry`, listed just before, to `details`. `account` as in
    /// [`TrustedPayees::of`].
    pub fn new(account: impl Into<AccountRef>, entry: &TrustedPayee, details: TrustedPayeeDetails) -> Self {
        Self { account: account.into(), entry: entry.clone(), details, reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The entry to change, as it was listed.
    pub fn entry(&self) -> &TrustedPayee {
        &self.entry
    }

    /// What it becomes.
    pub fn details(&self) -> &TrustedPayeeDetails {
        &self.details
    }
}

impl sealed::Sealed for ChangeTrustedPayee {}

impl Operation for ChangeTrustedPayee {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ChangeTrustedPayee;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKPWA` with the id of the entry; an order. Version 1 names all of
    /// the new details; version 2 exactly those the bank lets be changed
    /// ("Ändern … erlaubt" of `HIPWAS`), and a change of another one is
    /// refused before sending ([`NotOffered::NotAllowed`]), never dropped.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkpwa>()?;
        cx.permitted_to_user(Hkpwa::ID)?;
        let Self { entry, details, .. } = self;
        let id = entry_id(entry)?;
        let entry_name = Some(name(details.entry_name(), "entry_name")?);
        let payee_name = Some(name(details.name(), "payee_name")?);
        let payee_account = Some(details.account());
        let plan = Plan::new(Hkpwa::ID).acting_on(entry.id.as_str());
        if version == 1 {
            let required = cx.parameters::<HipwasV1>().and_then(|hipwas| hipwas.parameters.own_account_required);
            let account = own_account(&self.account, required, cx)?;
            return Ok(plan.segment(HkpwaV1 { account, id, entry_name, payee_name, payee_account }));
        }
        let ChangeEntryParameters {
            own_account_required,
            entry_name_changeable,
            payee_name_changeable,
            account_changeable,
        } = cx.parameters::<HipwasV2>().map(|hipwas| hipwas.parameters).ok_or_else(|| {
            let what = "a change whose conditions the bank does not state readably";
            Error::NotOffered(NotOffered::NotAllowed { segment: Hkpwa::ID, what })
        })?;
        let other_name = entry.entry_name() != Some(details.entry_name());
        let other_payee = entry.name() != Some(details.name());
        let other_account = entry.differs_from(&details.iban, details.bic.as_ref());
        let request = HkpwaV2 {
            account: own_account(&self.account, Some(own_account_required), cx)?,
            id,
            entry_name: changed(entry_name, entry_name_changeable, other_name, "the name of a trusted payee's entry")?,
            payee_name: changed(payee_name, payee_name_changeable, other_payee, "the name of a trusted payee")?,
            payee_account: changed(payee_account, account_changeable, other_account, "the account of a trusted payee")?,
        };
        Ok(plan.segment(request))
    }

    /// No data segment answers: the receipt names the entry's id.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(of_entry(answer))
    }
}

/// Removes an entry from the user's trusted payees (`HKPWL`): payments to
/// it need strong customer authentication again.
///
/// Emptying the whole list in one order ("Alle Einträge") is not offered:
/// the segment demands the id of an entry with it, whose meaning then is
/// not defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveTrustedPayee {
    account: AccountRef,
    entry: TrustedPayee,
    reference: Option<OrderRef>,
}

impl RemoveTrustedPayee {
    /// Removes `entry`. `account` as in [`TrustedPayees::of`].
    pub fn new(account: impl Into<AccountRef>, entry: &TrustedPayee) -> Self {
        Self { account: account.into(), entry: entry.clone(), reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The entry to remove.
    pub fn entry(&self) -> &TrustedPayee {
        &self.entry
    }
}

impl sealed::Sealed for RemoveTrustedPayee {}

impl Operation for RemoveTrustedPayee {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::RemoveTrustedPayee;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKPWL` with the id of the entry; an order. What the entry says is
    /// sent where the bank asks for it ("Senden der Whitelist-Daten
    /// erforderlich"), and the order refused before sending where it is not
    /// known. "Alle Einträge" is `N` where the segment demands the element
    /// and absent otherwise.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkpwl>()?;
        cx.permitted_to_user(Hkpwl::ID)?;
        let DeleteEntryParameters { own_account_required, entry_data_required, delete_all_allowed } =
            cx.parameters::<HipwlsV1>().map(|hipwls| hipwls.parameters).ok_or_else(|| {
                let what = "a deletion whose conditions the bank does not state readably";
                Error::NotOffered(NotOffered::NotAllowed { segment: Hkpwl::ID, what })
            })?;
        let missing = |field| Error::Invalid(EncodeError::Missing { field });
        let (entry_name, payee_name, payee_account) = match entry_data_required {
            true => {
                let entry_name = self.entry.entry_name().ok_or(missing("entry_name"))?;
                let payee_name = self.entry.name().ok_or(missing("payee_name"))?;
                let account = self.entry.account().ok_or(missing("payee_account"))?;
                let iban = account.iban().cloned().ok_or(missing("payee_account"))?;
                let payee_account = TrustedAccount { iban, bic: account.bic().cloned() };
                (Some(name(entry_name, "entry_name")?), Some(name(payee_name, "payee_name")?), Some(payee_account))
            }
            false => (None, None, None),
        };
        let request = HkpwlV1 {
            account: own_account(&self.account, Some(own_account_required), cx)?,
            id: entry_id(&self.entry)?,
            entry_name,
            payee_name,
            payee_account,
            all_entries: (delete_all_allowed && !entry_data_required).then_some(false),
        };
        Ok(Plan::new(Hkpwl::ID).segment(request).acting_on(self.entry.id.as_str()))
    }

    /// No data segment answers: the receipt names the entry's id.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(of_entry(answer))
    }
}

/// The user's own account for a bank that asks for one ("Eigene
/// Kontoverbindung erforderlich"); nothing for any other, also where the
/// bank does not say.
fn own_account(account: &AccountRef, required: Option<bool>, cx: &PlanCx<'_>) -> Result<Option<Kti>, Error> {
    match required {
        Some(true) => kti(account, cx).map(Some),
        Some(false) | None => Ok(None),
    }
}

/// The element of a change: sent where the bank lets it be changed, left
/// out where it does not and nothing changes, refused otherwise.
fn changed<T>(element: Option<T>, changeable: bool, differs: bool, what: &'static str) -> Result<Option<T>, Error> {
    match (changeable, differs) {
        (true, _) => Ok(element),
        (false, false) => Ok(None),
        (false, true) => Err(Error::NotOffered(NotOffered::NotAllowed { segment: CHANGE, what })),
    }
}

const CHANGE: SegmentId = SegmentId::from_static("HKPWA");

/// A name as an element: never cut, never empty.
fn name(text: &str, field: &'static str) -> Result<An<70>, Error> {
    if text.trim().is_empty() {
        return Err(Error::Invalid(EncodeError::Missing { field }));
    }
    An::new(text).map_err(|_| Error::Invalid(EncodeError::Invalid { field }))
}

fn entry_id(entry: &TrustedPayee) -> Result<EntryId, Error> {
    An::new(entry.id.as_str()).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "id" }))
}

/// The receipt of an order on an entry of the list.
fn of_entry(answer: &AnswerCx<'_, '_>) -> OrderReceipt {
    let id = answer.acted_on().and_then(|id| An::new(id).ok());
    payment::receipt(answer, id.as_ref())
}
