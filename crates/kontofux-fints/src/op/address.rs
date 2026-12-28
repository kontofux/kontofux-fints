//! How a request names an account: `kti` [Messages B.3.2] and `ktv`
//! [Messages B.3.1], from an [`AccountRef`] completed from the user
//! parameter data.

use crate::dialog::plan::PlanCx;
use crate::error::Error;
use crate::types::{AccountRef, BankCode};
use crate::v3::segment::EncodeError;
use crate::v3::segment::element::{An, Country};
use crate::v3::segment::group::{Kik, Kti, Ktv};

/// The account as `kti` [Messages B.3.2], following "Nationale
/// Kontoverbindung erlaubt" of `HISPAS`:
///
/// - `J`: IBAN and BIC together with the national elements where both are
///   known (banks such as Consorsbank, Postbank, norisbank and Deutsche
///   Bank identify the account by the national part and refuse IBAN and BIC
///   alone); the national elements alone where no IBAN and BIC are known
///   (a DKB credit card has no IBAN);
/// - `N`: "so darf nur die internationale Kontoverbindung durch IBAN und BIC
///   verwendet werden": IBAN and BIC only (comdirect refuses the national
///   elements with 3010); without a BIC the request is refused before
///   sending, because the user parameter data name none (take the account
///   from [`Accounts`](crate::op::Accounts), whose `HISPA` names it);
/// - no `HISPAS`: IBAN and BIC where both are known, the national elements
///   otherwise.
///
/// The national elements are completed from the user parameter data where
/// the application named the account by IBAN only. "Falls das Datenelement
/// IBAN belegt ist, so muss auch das Datenelement BIC belegt sein": an IBAN
/// without BIC is never sent.
pub(crate) fn kti(account: &AccountRef, cx: &PlanCx<'_>) -> Result<Kti, Error> {
    let account = national(account, cx);
    let allowed = cx.state().bank().and_then(|bank| bank.national_accounts_allowed());
    let sepa = account.iban().zip(account.bic());
    let domestic = national_elements(&account)?;
    let (sepa, domestic) = match (sepa, domestic, allowed) {
        (Some(sepa), Some(domestic), Some(true)) => (Some(sepa), Some(domestic)),
        (Some(sepa), _, _) => (Some(sepa), None),
        (None, Some(domestic), None | Some(true)) => (None, Some(domestic)),
        (None, _, _) => return Err(Error::Invalid(EncodeError::Missing { field: "bic" })),
    };
    let (number, subaccount, bank) = match domestic {
        Some((number, subaccount, bank)) => (Some(number), subaccount, Some(bank)),
        None => (None, None, None),
    };
    Ok(Kti {
        iban: sepa.map(|(iban, _)| iban.clone()),
        bic: sepa.map(|(_, bic)| bic.clone()),
        number,
        subaccount,
        bank,
    })
}

/// Another party's account as `kti`: IBAN and BIC, which go together
/// [Messages B.3.2]; `None` where one of them is not known.
pub(crate) fn foreign_kti(account: &AccountRef) -> Option<Kti> {
    let (iban, bic) = account.iban().cloned().zip(account.bic().cloned())?;
    Some(Kti { iban: Some(iban), bic: Some(bic), number: None, subaccount: None, bank: None })
}

/// The account with its national elements, from the user parameter data
/// where the application named it by IBAN only; IBAN and BIC stay those
/// the application named (the UPD name no BIC).
pub(crate) fn national(account: &AccountRef, cx: &PlanCx<'_>) -> AccountRef {
    let known = cx.account(account).map(|known| known.reference());
    let completed = match (account.number(), known) {
        (None, Some(known)) => known
            .number()
            .zip(known.bank())
            .and_then(|(number, bank)| account.clone().with_national(number, known.subaccount(), bank.clone()).ok()),
        _ => None,
    };
    completed.unwrap_or_else(|| account.clone())
}

/// The account as `ktv` [Messages B.3.1]: only its national form.
pub(crate) fn ktv(account: &AccountRef) -> Result<Ktv, Error> {
    let Some((number, subaccount, bank)) = national_elements(account)? else {
        return Err(Error::Invalid(EncodeError::Missing { field: "account" }));
    };
    Ok(Ktv { number, subaccount, bank })
}

/// Account number, subaccount feature and bank of the national form, if
/// the reference has number and bank.
fn national_elements(account: &AccountRef) -> Result<Option<(An<30>, Option<An<30>>, Kik)>, Error> {
    let (Some(number), Some(bank)) = (account.number(), account.bank()) else {
        return Ok(None);
    };
    let element = |text: &str| An::new(text).map_err(|_| invalid("account"));
    let subaccount = account.subaccount().map(element).transpose()?;
    Ok(Some((element(number)?, subaccount, kik(bank)?)))
}

/// A bank as `kik`.
pub(crate) fn kik(bank: &BankCode) -> Result<Kik, Error> {
    let country = Country::new(bank.country()).map_err(|_| invalid("bank"))?;
    Ok(Kik { country, code: Some(An::new(bank.code()).map_err(|_| invalid("bank"))?) })
}

fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}
