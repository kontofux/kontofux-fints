//! The payer's side of SEPA direct debits: which debits of an account can
//! still be returned (`HKDSB`) [Messages C.10.2.5.3], and returning one
//! ("Lastschriftwiderspruch", `HKDSW`) [Messages C.10.2.5.2].

use std::fmt;

use super::list::Window;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::OrderReceipt;
use crate::op::address::{foreign_kti, kti};
use crate::op::payment::btg;
use crate::op::standing;
use crate::sealed;
use crate::types::{AccountRef, Amount, Date, OrderId, OrderRef, Time, Touchdown};
use crate::v3::segment::business::debit::returned::{
    HidsbV1, HidsbsV1, HidswsV1, Hkdsb, HkdsbV1, Hkdsw, HkdswV1, ReturnReasonCode,
};
use crate::v3::segment::element::An;
use crate::v3::segment::group::Tsp;
use crate::v3::segment::{EncodeError, Family, Segment};

/// Lists the direct debits of an account that the payer can return
/// (`HKDSB`), each with what the bank knows of it. The bank may cut the
/// list into pages.
///
/// How far back the bank lists them is
/// [`DebitReturns::retention_days`](crate::state::DebitReturns::retention_days).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnableDebits {
    account: AccountRef,
    period: Window,
    touchdown: Option<Touchdown>,
}

impl ReturnableDebits {
    /// The debits of `account` (`&Account` or [`AccountRef`]) that can be
    /// returned.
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
    /// use kontofux_fints::op::ReturnableDebits;
    ///
    /// let step = access.execute(&credentials, ReturnableDebits::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), period: Window::default(), touchdown: None }
    }

    /// Only the debits booked on `date` or later ("Von Datum"), where the
    /// bank allows a period
    /// ([`DebitReturns::period_allowed`](crate::state::DebitReturns::period_allowed));
    /// otherwise the request is refused before sending
    /// ([`NotOffered::NotAllowed`]).
    #[must_use]
    pub fn since(mut self, date: Date) -> Self {
        self.period.from = Some(date);
        self
    }

    /// Only the debits booked on `date` or earlier ("Bis Datum"), under the
    /// same condition as [`Self::since`]. The date may lie in the future.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.period.until = Some(date);
        self
    }

    /// The period asked for: first and last booking date, if limited.
    pub fn period(&self) -> (Option<Date>, Option<Date>) {
        (self.period.from, self.period.until)
    }

    /// The account asked about.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for ReturnableDebits {}

impl Operation for ReturnableDebits {
    type Output = Vec<ReturnableDebit>;
    const KIND: OperationKind = OperationKind::ReturnableDebits;

    /// `HKDSB` for the account, the period asked for (only where "Zeitraum
    /// möglich" = J [Messages D]), no limit, and the touchdown point of the
    /// page before. Reading, not an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkdsb>()?;
        cx.permitted(&self.account, Hkdsb::ID)?;
        let allowed = cx.parameters::<HidsbsV1>().map(|hidsbs| hidsbs.parameters.period_allowed);
        let Window { from, until } = self.period.checked(Hkdsb::ID, allowed)?;
        let request = HkdsbV1 {
            account: kti(&self.account, cx)?,
            from,
            until,
            max_entries: None,
            touchdown: self.touchdown.clone(),
        };
        Ok(Plan::new(Hkdsb::ID).segment(request))
    }

    /// One `HIDSB` per debit; return code 3010 without one is an empty list,
    /// an answer with neither is
    /// [`MissingSegment`](crate::error::ProtocolError::MissingSegment). A
    /// debit whose debited account the library cannot represent is left out
    /// and the reply marked incomplete. An account listed by its national
    /// number is completed with the IBAN of the user parameter data, which
    /// name no BIC ([`ReturnableDebit::with_known_account`]).
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ReturnableDebit>, Error> {
        let answers = answer.responses::<HidsbV1>()?;
        if answers.is_empty() {
            answer.states_none(HidsbV1::ID)?;
        }
        let count = answers.len();
        let mut debits: Vec<_> = answers.into_iter().filter_map(ReturnableDebit::listed).collect();
        answer.left_out(HidsbV1::ID, count.saturating_sub(debits.len()));
        for debit in &mut debits {
            if debit.account.iban().is_none() {
                if let Some(known) = answer.user_account(&debit.account) {
                    debit.account = known.reference().clone();
                }
            }
        }
        Ok(debits)
    }
}

paged_by_touchdown!(ReturnableDebits);

/// A direct debit booked, or about to be booked, on the user's account,
/// with what identifies it to the bank: as the bank lists it (`HIDSB`), or
/// put together from a statement ([`ReturnableDebit::new`]).
#[derive(Clone, PartialEq, Eq)]
pub struct ReturnableDebit {
    account: AccountRef,
    booked: Date,
    booked_time: Option<Time>,
    amount: Amount,
    creditor_account: Option<AccountRef>,
    creditor_name: Option<String>,
    transaction_code: Option<String>,
    end_to_end_id: Option<String>,
    mandate_id: Option<String>,
    creditor_id: Option<String>,
    purpose: Option<String>,
    order_id: Option<OrderId>,
    value_date: Option<Date>,
    returned: bool,
    returned_on: Option<Date>,
}

impl ReturnableDebit {
    /// A debit the user knows from elsewhere, for example a statement: of
    /// `amount`, booked on `account` on `booked`. "In diesem Fall müssen dem
    /// Kunden jedoch die für den Geschäftsvorfall notwendigen Angaben zur
    /// Buchung vorliegen" [Messages C.10.2.5.2]: give everything the
    /// statement says with the `with_…` methods. It can be returned only
    /// where the bank identifies a debit by its data
    /// ([`DebitReturns::order_data_required`](crate::state::DebitReturns::order_data_required)),
    /// which needs at least the creditor's name, IBAN and BIC.
    pub fn new(account: impl Into<AccountRef>, booked: Date, amount: Amount) -> Self {
        Self {
            account: account.into(),
            booked,
            booked_time: None,
            amount,
            creditor_account: None,
            creditor_name: None,
            transaction_code: None,
            end_to_end_id: None,
            mandate_id: None,
            creditor_id: None,
            purpose: None,
            order_id: None,
            value_date: None,
            returned: false,
            returned_on: None,
        }
    }

    /// The debit with the time of its booking.
    #[must_use]
    pub fn with_booked_time(mut self, time: Time) -> Self {
        self.booked_time = Some(time);
        self
    }

    /// The debit with its creditor: name (at most 70 characters) and
    /// account.
    #[must_use]
    pub fn with_creditor(mut self, name: impl Into<String>, account: Option<AccountRef>) -> Self {
        self.creditor_name = Some(name.into());
        self.creditor_account = account;
        self
    }

    /// The debit with its creditor's account, where the name is not known.
    #[must_use]
    pub fn with_creditor_account(mut self, account: AccountRef) -> Self {
        self.creditor_account = Some(account);
        self
    }

    /// The debit with its "Code zur Identifizierung des Geschäfts": SWIFT
    /// transaction code, business transaction code (GVC), Primanota number
    /// and text key extension, joined by `+` [Messages D].
    #[must_use]
    pub fn with_transaction_code(mut self, code: impl Into<String>) -> Self {
        self.transaction_code = Some(code.into());
        self
    }

    /// The debit with its end-to-end id.
    #[must_use]
    pub fn with_end_to_end_id(mut self, id: impl Into<String>) -> Self {
        self.end_to_end_id = Some(id.into());
        self
    }

    /// The debit with the reference of its mandate.
    #[must_use]
    pub fn with_mandate_id(mut self, id: impl Into<String>) -> Self {
        self.mandate_id = Some(id.into());
        self
    }

    /// The debit with the creditor identifier.
    #[must_use]
    pub fn with_creditor_id(mut self, id: impl Into<String>) -> Self {
        self.creditor_id = Some(id.into());
        self
    }

    /// The debit with its purpose (at most 140 characters).
    #[must_use]
    pub fn with_purpose(mut self, purpose: impl Into<String>) -> Self {
        self.purpose = Some(purpose.into());
        self
    }

    /// The debit with the bank's id ("Auftragsidentifikation" of its list),
    /// kept by the application.
    #[must_use]
    pub fn with_order_id(mut self, id: OrderId) -> Self {
        self.order_id = Some(id);
        self
    }

    /// The debit with its value date.
    #[must_use]
    pub fn with_value_date(mut self, date: Date) -> Self {
        self.value_date = Some(date);
        self
    }

    /// The debit with its debited account completed from `account`, the one
    /// the list was asked for, if both are the same: a bank may list it
    /// without the BIC, and an IBAN without its BIC is never sent [Messages
    /// B.3.2]. Another account changes nothing.
    #[must_use]
    pub fn with_known_account(mut self, account: &AccountRef) -> Self {
        let listed = &self.account;
        let same = match (listed.iban(), account.iban()) {
            (Some(listed), Some(known)) => listed == known,
            _ => {
                listed.number().is_some()
                    && (listed.number(), listed.subaccount(), listed.bank())
                        == (account.number(), account.subaccount(), account.bank())
            }
        };
        if same && listed.bic().is_none() && account.bic().is_some() {
            self.account = account.clone();
        }
        self
    }

    fn listed(hidsb: HidsbV1) -> Option<Self> {
        let text = |text: Option<&str>| text.map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
        Some(Self {
            account: standing::account(&hidsb.account)?,
            booked: hidsb.booked.date,
            booked_time: hidsb.booked.time,
            amount: Amount { value: hidsb.amount.value, currency: hidsb.amount.currency },
            creditor_account: hidsb
                .creditor_account
                .as_ref()
                .and_then(standing::account)
                .filter(|account| account.iban().is_some()),
            creditor_name: text(hidsb.creditor_name.as_ref().map(An::as_str)),
            transaction_code: text(hidsb.transaction_code.as_ref().map(An::as_str)),
            end_to_end_id: text(hidsb.end_to_end_id.as_ref().map(An::as_str)),
            mandate_id: text(hidsb.mandate_id.as_ref().map(An::as_str)),
            creditor_id: text(hidsb.creditor_id.as_ref().map(An::as_str)),
            purpose: text(hidsb.purpose.as_ref().map(An::as_str)),
            order_id: hidsb.order_id.map(|id| OrderId::from_wire(id.as_str().to_owned())),
            value_date: hidsb.value_date,
            returned: hidsb.revoked,
            returned_on: hidsb.revoked_on.filter(|_| hidsb.revoked),
        })
    }

    /// The debited account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// When the debit is booked ("Buchungszeitpunkt"): a day in the future
    /// for one the bank only announces, which can be refused before it is
    /// booked.
    pub fn booked(&self) -> Date {
        self.booked
    }

    /// The time of the booking, if known.
    pub fn booked_time(&self) -> Option<Time> {
        self.booked_time
    }

    /// The amount debited.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// The account of the creditor ("Zahlungsempfänger"), if known by its
    /// IBAN.
    pub fn creditor_account(&self) -> Option<&AccountRef> {
        self.creditor_account.as_ref()
    }

    /// The creditor's name.
    pub fn creditor_name(&self) -> Option<&str> {
        self.creditor_name.as_deref()
    }

    /// The "Code zur Identifizierung des Geschäfts"
    /// ([`Self::with_transaction_code`]).
    pub fn transaction_code(&self) -> Option<&str> {
        self.transaction_code.as_deref()
    }

    /// The end-to-end id.
    pub fn end_to_end_id(&self) -> Option<&str> {
        self.end_to_end_id.as_deref()
    }

    /// The reference of the mandate.
    pub fn mandate_id(&self) -> Option<&str> {
        self.mandate_id.as_deref()
    }

    /// The creditor identifier.
    pub fn creditor_id(&self) -> Option<&str> {
        self.creditor_id.as_deref()
    }

    /// The purpose.
    pub fn purpose(&self) -> Option<&str> {
        self.purpose.as_deref()
    }

    /// The bank's id of the debit, if it gives one.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// The value date ("Valuta").
    pub fn value_date(&self) -> Option<Date> {
        self.value_date
    }

    /// Whether the bank lists the debit as returned already ("Widerrufen"):
    /// it is not returned a second time.
    pub fn is_returned(&self) -> bool {
        self.returned
    }

    /// When it was returned, if the bank says so.
    pub fn returned_on(&self) -> Option<Date> {
        self.returned_on
    }
}

impl fmt::Debug for ReturnableDebit {
    /// Date, amount and state: names, accounts and references are the
    /// user's data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReturnableDebit")
            .field("booked", &self.booked)
            .field("amount", &self.amount)
            .field("returned", &self.returned)
            .finish_non_exhaustive()
    }
}

/// Why the payer returns a debit ("Rückgabegrund" [Messages D]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReturnReason {
    /// The payer gave the creditor no mandate (`MD01`): the debit was not
    /// authorised.
    NoMandate,
    /// The payer objects to a debit covered by a mandate (`MD06`), for
    /// which the scheme needs no explanation.
    Disputed,
}

impl ReturnReason {
    fn code(self) -> ReturnReasonCode {
        match self {
            Self::NoMandate => ReturnReasonCode::NoMandate,
            Self::Disputed => ReturnReasonCode::Disputed,
        }
    }
}

/// Returns a direct debit (`HKDSW`, "SEPA-Lastschriftwiderspruch"): the
/// amount comes back to the user's account and the creditor usually pays a
/// fee, which the user should be told ("Der Kunde sollte darauf hingewiesen
/// werden" [Messages C.10.2.5.2]).
///
/// An order like a payment: after an unclear answer it is in doubt and not
/// sent again. B2B debits cannot be returned; whether another one is still
/// within the scheme's period is the bank's to decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnDirectDebit {
    debit: ReturnableDebit,
    reason: Option<ReturnReason>,
    reference: Option<OrderRef>,
}

impl ReturnDirectDebit {
    /// Returns `debit`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// use kontofux_fints::op::{ReturnDirectDebit, ReturnReason, ReturnableDebits};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, ReturnableDebits::of(account))? else { return Ok(()) };
    /// if let Some(debit) = listed.value().first() {
    ///     let step = access.execute(&credentials, ReturnDirectDebit::new(debit).because(ReturnReason::Disputed))?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(debit: &ReturnableDebit) -> Self {
        Self { debit: debit.clone(), reason: None, reference: None }
    }

    /// Gives the reason, which is optional.
    #[must_use]
    pub fn because(mut self, reason: ReturnReason) -> Self {
        self.reason = Some(reason);
        self
    }

    /// Gives the order the application's own reference ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The debit to return.
    pub fn debit(&self) -> &ReturnableDebit {
        &self.debit
    }

    /// The reason given.
    pub fn reason(&self) -> Option<ReturnReason> {
        self.reason
    }
}

impl sealed::Sealed for ReturnDirectDebit {}

impl Operation for ReturnDirectDebit {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::ReturnDirectDebit;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKDSW` with everything known of the debit ("sollten möglichst viele
    /// Daten der Buchung angegeben werden") and the bank's id, "empfohlen …
    /// zu verwenden"; an order. Refused before sending where the debit lacks
    /// what the bank identifies it by: its data or the id, as "Senden der
    /// Auftragsdaten erforderlich" says; the data where the parameters do
    /// not say. Refused, too, for a debit listed as returned.
    ///
    /// Where the id names the debit, an optional text the order cannot
    /// carry (a line break, a character outside ISO 8859-1, one longer than
    /// the element), as a bank may list it, is left out: it must not keep
    /// the user from the return. Without the id it is refused.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkdsw>()?;
        let debit = &self.debit;
        cx.permitted(&debit.account, Hkdsw::ID)?;
        if debit.returned {
            let what = "returning a debit the bank lists as returned";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkdsw::ID, what }));
        }
        let data_required = cx.parameters::<HidswsV1>().is_none_or(|hidsws| hidsws.parameters.order_data_required);
        let missing = |field| Error::Invalid(EncodeError::Missing { field });
        let creditor_account = debit.creditor_account.as_ref().and_then(foreign_kti);
        let optional = |value: Option<&str>, field| text(value, field, debit.order_id.is_some());
        let creditor_name = text(debit.creditor_name.as_deref(), "creditor_name", !data_required)?;
        match (data_required, creditor_account.is_some(), creditor_name.is_some(), &debit.order_id) {
            (true, false, _, _) => return Err(missing("creditor_account")),
            (true, _, false, _) => return Err(missing("creditor_name")),
            (false, _, _, None) => return Err(missing("order_id")),
            _ => {}
        }
        let request = HkdswV1 {
            account: Some(kti(&debit.account, cx)?),
            booked: Some(Tsp { date: debit.booked, time: debit.booked_time }),
            amount: Some(btg(debit.amount)),
            creditor_account,
            creditor_name,
            transaction_code: optional(debit.transaction_code.as_deref(), "transaction_code")?,
            end_to_end_id: optional(debit.end_to_end_id.as_deref(), "end_to_end_id")?,
            mandate_id: optional(debit.mandate_id.as_deref(), "mandate_id")?,
            creditor_id: optional(debit.creditor_id.as_deref(), "creditor_id")?,
            reason: self.reason.map(ReturnReason::code),
            purpose: text(debit.purpose.as_deref(), "purpose", debit.order_id.is_some())?,
            order_id: text(debit.order_id.as_ref().map(OrderId::as_str), "order_id", false)?,
        };
        let plan = Plan::new(Hkdsw::ID).segment(request);
        Ok(match &debit.order_id {
            Some(id) => plan.acting_on(id.as_str()),
            None => plan,
        })
    }

    /// No data segment answers [Messages C.10.2.5.2]: the receipt names the
    /// bank's id of the debit, if it has one.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(super::receipt(answer, None))
    }
}

/// A text of the debit as an element, never cut: one the element cannot
/// hold is left out where it is `dispensable`, and refused before sending
/// otherwise.
fn text<const N: usize>(value: Option<&str>, field: &'static str, dispensable: bool) -> Result<Option<An<N>>, Error> {
    match value.filter(|value| !value.is_empty()).map(An::new).transpose() {
        Ok(element) => Ok(element),
        Err(_) if dispensable => Ok(None),
        Err(_) => Err(Error::Invalid(EncodeError::Invalid { field })),
    }
}
