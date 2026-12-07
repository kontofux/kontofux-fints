//! The balance of an account (`HKSAL`) [Messages C.2.1.2; HBCI 2.2 VII.2.2].

use super::address::{kti, ktv, national};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, ProtocolError};
use crate::sealed;
use crate::types::{AccountRef, Amount, Currency, Date, Time};
use crate::v3::segment::Segment;
use crate::v3::segment::business::balance::{
    HisalV5, HisalV6, HisalV7, HisalV8, Hksal, HksalV5, HksalV6, HksalV7, HksalV8,
};
use crate::v3::segment::group::{Btg, CreditDebit, Kti, Ktv, Sdo, Tsp};

/// Asks for the balance of an account (`HKSAL`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Balance {
    account: AccountRef,
}

impl Balance {
    /// The balance of an account: an [`Account`](crate::state::Account) from the bank (`&account`)
    /// or an [`AccountRef`] the application kept.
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
    /// use kontofux_fints::op::Balance;
    ///
    /// let step = access.execute(&credentials, Balance::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into() }
    }

    /// The account asked about.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }
}

impl sealed::Sealed for Balance {}

impl Operation for Balance {
    type Output = Balances;
    const KIND: OperationKind = OperationKind::Balance;

    /// `HKSAL` for the one account, "Alle Konten" `N`, in the highest
    /// version both sides support: `ktv` in versions 5 and 6, `kti` from
    /// version 7 [HBCI 2.2 VII.2.2; Messages C.2.1.2.1 to C.2.1.2.3].
    /// Refused before sending if the user parameter data do not permit it
    /// for the account.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hksal>()?;
        cx.permitted(&self.account, HksalV8::ID)?;
        let plan = Plan::new(HksalV8::ID);
        let national = || -> Result<HksalV6, Error> {
            let account = ktv(&national(&self.account, cx))?;
            Ok(HksalV6 { account, all_accounts: false, max_entries: None, touchdown: None })
        };
        Ok(match version {
            5 => plan.segment(HksalV5::from(national()?)),
            6 => plan.segment(national()?),
            7 => plan.segment(HksalV7 {
                account: kti(&self.account, cx)?,
                all_accounts: false,
                max_entries: None,
                touchdown: None,
            }),
            _ => plan.segment(HksalV8 {
                account: kti(&self.account, cx)?,
                all_accounts: false,
                max_entries: None,
                touchdown: None,
            }),
        })
    }

    /// The balances of the one `HISAL` that answers the request. The
    /// segment may occur n times (one per account with "Alle Konten" `J`);
    /// the request names one account, so several answers are refused
    /// ([`ProtocolError::RepeatedSegment`]) instead of one picked at
    /// random.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Balances, Error> {
        let mut found = Vec::new();
        found.extend(answer.responses::<HisalV8>()?.into_iter().map(Balances::from_v8));
        found.extend(answer.responses::<HisalV7>()?.into_iter().map(Balances::from_v7));
        found.extend(answer.responses::<HisalV6>()?.into_iter().map(Balances::from_v6));
        found.extend(answer.responses::<HisalV5>()?.into_iter().map(Balances::from_v5));
        let mut found = found.into_iter();
        match (found.next(), found.next()) {
            (Some(balances), None) => Ok(balances),
            (None, _) => Err(Error::Protocol(ProtocolError::MissingSegment(HisalV8::ID))),
            (Some(_), Some(_)) => Err(Error::Protocol(ProtocolError::RepeatedSegment(HisalV8::ID))),
        }
    }
}

/// One balance: amount and the point in time it refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceEntry {
    amount: Amount,
    date: Date,
    time: Option<Time>,
}

impl BalanceEntry {
    /// The balance; negative for a debit balance.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// The date of the balance.
    pub fn date(&self) -> Date {
        self.date
    }

    /// The time of the balance, if the bank states one.
    pub fn time(&self) -> Option<Time> {
        self.time
    }

    /// A balance of `sdo` (Messages B.4): debit is negative.
    fn from_sdo(sdo: &Sdo) -> Self {
        let amount = amount(&sdo.amount);
        let value = match sdo.sign {
            CreditDebit::Credit => amount.value,
            CreditDebit::Debit => amount.value.negated(),
        };
        Self { amount: Amount { value, ..amount }, date: sdo.date, time: sdo.time }
    }
}

fn amount(btg: &Btg) -> Amount {
    Amount { value: btg.value, currency: btg.currency }
}

/// The balances a bank reports for an account (`HISAL`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Balances {
    account: Option<AccountRef>,
    product_name: String,
    currency: Currency,
    booked: BalanceEntry,
    pending: Option<BalanceEntry>,
    credit_line: Option<Amount>,
    available: Option<Amount>,
    used: Option<Amount>,
    overdraft: Option<Amount>,
    booked_at: Option<(Date, Option<Time>)>,
    due_date: Option<Date>,
    seizable: Option<Amount>,
}

/// The elements every `HISAL` version has, borrowed from `$hisal`.
macro_rules! common {
    ($hisal:ident) => {
        Common {
            product_name: $hisal.product_name.as_str(),
            currency: $hisal.currency,
            booked: &$hisal.booked,
            pending: $hisal.pending.as_ref(),
            credit_line: $hisal.credit_line.as_ref(),
            available: $hisal.available.as_ref(),
            used: $hisal.used.as_ref(),
            due_date: $hisal.due_date,
        }
    };
}

/// The elements every `HISAL` version has.
struct Common<'a> {
    product_name: &'a str,
    currency: Currency,
    booked: &'a Sdo,
    pending: Option<&'a Sdo>,
    credit_line: Option<&'a Btg>,
    available: Option<&'a Btg>,
    used: Option<&'a Btg>,
    due_date: Option<Date>,
}

impl Balances {
    fn from_common(account: Option<AccountRef>, common: Common<'_>) -> Self {
        Self {
            account,
            product_name: common.product_name.to_owned(),
            currency: common.currency,
            booked: BalanceEntry::from_sdo(common.booked),
            pending: common.pending.map(BalanceEntry::from_sdo),
            credit_line: common.credit_line.map(amount),
            available: common.available.map(amount),
            used: common.used.map(amount),
            overdraft: None,
            booked_at: None,
            due_date: common.due_date,
            seizable: None,
        }
    }

    fn from_v5(hisal: HisalV5) -> Self {
        let mut balances = Self::from_common(national_account(&hisal.account), common!(hisal));
        balances.booked_at = hisal.booking_date.map(|date| (date, hisal.booking_time));
        balances
    }

    fn from_v6(hisal: HisalV6) -> Self {
        let balances = Self::from_common(national_account(&hisal.account), common!(hisal));
        balances.with_newer(hisal.overdraft.as_ref(), hisal.booking_time.as_ref())
    }

    fn from_v7(hisal: HisalV7) -> Self {
        let balances = Self::from_common(international_account(&hisal.account), common!(hisal));
        balances.with_newer(hisal.overdraft.as_ref(), hisal.booking_time.as_ref())
    }

    fn from_v8(hisal: HisalV8) -> Self {
        let balances = Self::from_common(international_account(&hisal.account), common!(hisal));
        let mut balances = balances.with_newer(hisal.overdraft.as_ref(), hisal.booking_time.as_ref());
        balances.seizable = hisal.seizable.as_ref().map(amount);
        balances
    }

    /// Adds "Überziehung" and "Buchungszeitpunkt" of version 6 and later.
    fn with_newer(mut self, overdraft: Option<&Btg>, booked_at: Option<&Tsp>) -> Self {
        self.overdraft = overdraft.map(amount);
        self.booked_at = booked_at.map(|tsp| (tsp.date, tsp.time));
        self
    }

    /// The account the bank reports the balance for ("Kontoverbindung
    /// Auftraggeber"), as it names it; `None` if the library cannot
    /// represent it.
    pub fn account(&self) -> Option<&AccountRef> {
        self.account.as_ref()
    }

    /// The bank's product name ("Kontoproduktbezeichnung").
    pub fn product_name(&self) -> &str {
        &self.product_name
    }

    /// The account currency ("Kontowährung").
    pub fn currency(&self) -> Currency {
        self.currency
    }

    /// The booked balance ("Gebuchter Saldo").
    pub fn booked(&self) -> &BalanceEntry {
        &self.booked
    }

    /// "Saldo der vorgemerkten Umsätze": [Messages D] "Saldo der noch nicht
    /// verbuchten Umsätze", the balance *of* the transactions not booked
    /// yet, not the account balance including them. Banks differ: some
    /// send the balance including them here. Show it as "pending", never as
    /// the current balance.
    pub fn pending(&self) -> Option<&BalanceEntry> {
        self.pending.as_ref()
    }

    /// The credit line ("Kreditlinie").
    pub fn credit_line(&self) -> Option<Amount> {
        self.credit_line
    }

    /// The amount available for disposal ("Verfügbarer Betrag"), never
    /// negative: an overdrawn account reports zero and the overdraft in
    /// [`Self::overdraft`].
    pub fn available(&self) -> Option<Amount> {
        self.available
    }

    /// The amount already used ("Bereits verfügter Betrag").
    pub fn used(&self) -> Option<Amount> {
        self.used
    }

    /// The overdraft beyond what is available ("Überziehung"), set only
    /// when the available amount is zero [Messages C.2.1.2]. Version 5
    /// has no such element.
    pub fn overdraft(&self) -> Option<Amount> {
        self.overdraft
    }

    /// When the booked balance was booked ("Buchungszeitpunkt",
    /// "Buchungsdatum/-uhrzeit des Saldos").
    pub fn booked_at(&self) -> Option<(Date, Option<Time>)> {
        self.booked_at
    }

    /// "Fälligkeit": the due date of a credit card account.
    pub fn due_date(&self) -> Option<Date> {
        self.due_date
    }

    /// "Ab Monatswechsel pfändbar" (version 8): the amount that can be
    /// seized from the turn of the month.
    pub fn seizable(&self) -> Option<Amount> {
        self.seizable
    }
}

/// The account of a `ktv`, if the library can represent it.
fn national_account(ktv: &Ktv) -> Option<AccountRef> {
    let bank = crate::state::bank_code(&ktv.bank)?;
    AccountRef::national(ktv.number.as_str(), ktv.subaccount.as_ref().map(|sub| sub.as_str()), bank).ok()
}

/// The account of a `kti`: IBAN and BIC with the national elements where
/// the bank sends them.
fn international_account(kti: &Kti) -> Option<AccountRef> {
    let sepa = kti.iban.clone().map(|iban| AccountRef::sepa(iban, kti.bic.clone()));
    let bank = kti.bank.as_ref().and_then(crate::state::bank_code);
    match (sepa, kti.number.as_ref(), bank) {
        (Some(sepa), Some(number), Some(bank)) => {
            let subaccount = kti.subaccount.as_ref().map(|sub| sub.as_str());
            Some(sepa.clone().with_national(number.as_str(), subaccount, bank).unwrap_or(sepa))
        }
        (Some(sepa), _, _) => Some(sepa),
        (None, Some(number), Some(bank)) => {
            AccountRef::national(number.as_str(), kti.subaccount.as_ref().map(|sub| sub.as_str()), bank).ok()
        }
        (None, _, _) => None,
    }
}
