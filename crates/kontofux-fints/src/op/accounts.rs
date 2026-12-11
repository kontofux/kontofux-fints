//! Listing the user's SEPA accounts (`HKSPA`) [Messages C.10.1].

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::sealed;
use crate::state::{Account, bank_code};
use crate::types::{AccountRef, Touchdown};
use crate::v3::segment::Segment;
use crate::v3::segment::business::accounts::{HispaV1, HispaV2, HispaV3, Hkspa, HkspaV1, HkspaV2, HkspaV3};
use crate::v3::segment::group::Ktz;

/// Lists the user's SEPA accounts (`HKSPA`). The bank may cut a long list
/// (code 3040): the operation is [`Paged`](crate::op::Paged) in versions 2 and 3
/// [Messages C.10.1.4, C.10.1.5].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accounts {
    touchdown: Option<Touchdown>,
}

impl Accounts {
    /// All accounts the user may access.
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
    /// use kontofux_fints::op::Accounts;
    ///
    /// let step = access.execute(&credentials, Accounts::all())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn all() -> Self {
        Self { touchdown: None }
    }
}

paged_by_touchdown!(Accounts);

impl sealed::Sealed for Accounts {}

impl Operation for Accounts {
    type Output = Vec<Account>;
    const KIND: OperationKind = OperationKind::Accounts;

    /// `HKSPA` without accounts, which asks for all of them, in the highest
    /// version the bank offers, from the touchdown point of a continued
    /// request [Messages C.10.1.3 to C.10.1.5]. Version 1 has no touchdown
    /// point: a bank that offers only it does not cut the list.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let plan = Plan::new(HkspaV3::ID);
        let touchdown = self.touchdown.clone();
        Ok(match cx.version::<Hkspa>()? {
            1 => plan.segment(HkspaV1 { accounts: Vec::new() }),
            2 => plan.segment(HkspaV2 { accounts: Vec::new(), max_entries: None, touchdown }),
            _ => plan.segment(HkspaV3 { accounts: Vec::new(), max_entries: None, touchdown }),
        })
    }

    /// The SEPA accounts of `HISPA` (`ktz`, Messages B.3.3) with what the
    /// user parameter data say about each: holder, product, currency and the
    /// transactions it permits. A `ktz` with "Kontoverwendung SEPA" `N` (a
    /// securities account, which has no IBAN [Messages B.3.3]) is not one.
    /// A SEPA account the library cannot represent is left out and the reply
    /// marked incomplete. Accounts the bank lists as no SEPA
    /// accounts ("SEPA-Konto" N: a credit card addressed nationally, a
    /// depot) are not SEPA accounts and not part of this list; they are in
    /// the user parameter data (`UserParameters::accounts`).
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<Account>, Error> {
        let mut listed: Vec<Ktz> =
            answer.responses::<HispaV3>()?.into_iter().flat_map(|hispa| hispa.accounts).collect();
        listed.extend(answer.responses::<HispaV2>()?.into_iter().flat_map(|hispa| hispa.accounts));
        listed.extend(answer.responses::<HispaV1>()?.into_iter().flat_map(|hispa| hispa.accounts));
        let sepa: Vec<&Ktz> = listed.iter().filter(|ktz| ktz.sepa).collect();
        let (accounts, left_out): (Vec<_>, Vec<_>) =
            sepa.iter().map(|ktz| account(ktz, answer)).partition(Option::is_some);
        answer.left_out(HispaV3::ID, left_out.len());
        Ok(accounts.into_iter().flatten().collect())
    }
}

/// One listed account, completed from the user parameter data. With an
/// IBAN whose national part does not validate, the IBAN alone names it, as
/// in the user parameter data ([`Account`] from `HIUPD`).
fn account(ktz: &Ktz, answer: &AnswerCx<'_, '_>) -> Option<Account> {
    let subaccount = ktz.subaccount.as_ref().map(|subaccount| subaccount.as_str());
    let bank = bank_code(&ktz.bank);
    let reference = match (&ktz.iban, bank) {
        (Some(iban), bank) => {
            let sepa = AccountRef::sepa(iban.clone(), ktz.bic.clone());
            let national = bank.and_then(|bank| sepa.clone().with_national(ktz.number.as_str(), subaccount, bank).ok());
            national.unwrap_or(sepa)
        }
        (None, Some(bank)) => AccountRef::national(ktz.number.as_str(), subaccount, bank).ok()?,
        (None, None) => return None,
    };
    let known = answer.user_account(&reference);
    Some(Account {
        holder: known.map(|account| account.holder.clone()).unwrap_or_default(),
        product_name: known.and_then(|account| account.product_name.clone()),
        currency: known.and_then(|account| account.currency),
        permitted: known.map(|account| account.permitted.clone()).unwrap_or_default(),
        // An account the UPD do not list: the bank decides.
        complete_list: known.is_some_and(|account| account.complete_list),
        limit: known.and_then(|account| account.limit),
        transaction_limits: known.map(|account| account.transaction_limits.clone()).unwrap_or_default(),
        reference,
    })
}
