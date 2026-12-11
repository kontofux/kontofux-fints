//! Saldenabfrage, `HKSAL` [Messages C.2.1.2].

use kontofux_fints::types::Amount;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::balance::{
    BalanceParameters, HisalV5, HisalV6, HisalV7, HisalV8, HisalsV5, HisalsV6, HisalsV7, HisalsV8, HksalV5, HksalV6,
    HksalV7, HksalV8,
};
use kontofux_fints::v3::segment::group::{Btg, CreditDebit, Sdo, Tsp};
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, Named, btg, head, text};
use super::{Cx, Handler};
use crate::bank::account::MockBalance;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct Balance;

impl Handler for Balance {
    fn transaction(&self) -> Transaction {
        Transaction::Balance
    }

    /// `HISALS` in the scenario's versions (default 8) [HBCI 2.2 VII.2.2;
    /// Messages C.2.1.2.1 to C.2.1.2.3].
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::Balance, &[5, 6, 7, 8]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                5 => deferred(HisalsV5 { max_orders, min_signatures }, at),
                6 => deferred(HisalsV6 { max_orders, min_signatures, security_class }, at),
                7 => deferred(HisalsV7 { max_orders, min_signatures, security_class }, at),
                _ => {
                    let parameters = BalanceParameters { max_entries_allowed: false };
                    deferred(HisalsV8 { max_orders, min_signatures, security_class, parameters }, at)
                }
            })
            .collect())
    }

    /// `HISAL` in the version of the request, or 3010 "no entries" for an
    /// account without a balance in the scenario.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let named = match request.head().version {
            5 => decode::<HksalV5>(*request).map(|hksal| Named::National(hksal.account)),
            6 => decode::<HksalV6>(*request).map(|hksal| Named::National(hksal.account)),
            7 => decode::<HksalV7>(*request).map(|hksal| Named::International(hksal.account)),
            _ => decode::<HksalV8>(*request).map(|hksal| Named::International(hksal.account)),
        };
        let Ok(named) = named else {
            cx.answer.segment(cx.reference, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let balance = cx.scenario.balances.iter().find(|balance| named.is(&balance.account));
        let Some(balance) = balance else {
            cx.answer.segment(cx.reference, 3010, "Keine Einträge vorhanden.");
            return Ok(());
        };
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        let segment = hisal(named, request.head().version, balance, cx.reference)?;
        cx.answer.data(segment);
        Ok(())
    }
}

/// `HISAL` for `balance` in the version of the request: version 5 or 6 for
/// an account named nationally, 7 or 8 for one named by IBAN, referring to the
/// request segment `reference` [Messages C.2.1.2].
fn hisal(named: Named, version: u16, balance: &MockBalance, reference: u16) -> Result<Deferred, EncodeError> {
    let at = Some(reference);
    let parts = Parts::of(balance)?;
    let product_name = text("Girokonto")?;
    let currency = balance.booked.currency;
    Ok(match (named, version) {
        (Named::National(account), 5) => deferred(
            HisalV5 {
                account,
                product_name,
                currency,
                booked: parts.booked,
                pending: parts.pending,
                credit_line: parts.credit_line,
                available: parts.available,
                used: parts.used,
                booking_date: Some(balance.booked_at.map_or(balance.date, |(date, _)| date)),
                booking_time: balance.booked_at.and_then(|(_, time)| time),
                due_date: balance.due_date,
            },
            at,
        ),
        (Named::National(account), _) => deferred(
            HisalV6 {
                account,
                product_name,
                currency,
                booked: parts.booked,
                pending: parts.pending,
                credit_line: parts.credit_line,
                available: parts.available,
                used: parts.used,
                overdraft: parts.overdraft,
                booking_time: parts.booked_at,
                due_date: balance.due_date,
            },
            at,
        ),
        (Named::International(account), 7) => deferred(
            HisalV7 {
                account,
                product_name,
                currency,
                booked: parts.booked,
                pending: parts.pending,
                credit_line: parts.credit_line,
                available: parts.available,
                used: parts.used,
                overdraft: parts.overdraft,
                booking_time: parts.booked_at,
                due_date: balance.due_date,
            },
            at,
        ),
        (Named::International(account), _) => deferred(
            HisalV8 {
                account,
                product_name,
                currency,
                booked: parts.booked,
                pending: parts.pending,
                credit_line: parts.credit_line,
                available: parts.available,
                used: parts.used,
                overdraft: parts.overdraft,
                booking_time: parts.booked_at,
                due_date: balance.due_date,
                seizable: parts.seizable,
            },
            at,
        ),
    })
}

/// The balance as `HISAL` writes it (Messages B.4: `sdo` with a sign, `btg`
/// without one).
struct Parts {
    booked: Sdo,
    pending: Option<Sdo>,
    credit_line: Option<Btg>,
    available: Option<Btg>,
    used: Option<Btg>,
    overdraft: Option<Btg>,
    booked_at: Option<Tsp>,
    seizable: Option<Btg>,
}

impl Parts {
    fn of(balance: &MockBalance) -> Result<Self, EncodeError> {
        Ok(Self {
            booked: sdo(&balance.booked, balance)?,
            pending: balance.pending.as_ref().map(|pending| sdo(pending, balance)).transpose()?,
            credit_line: balance.credit_line.as_ref().map(btg).transpose()?,
            available: balance.available.as_ref().map(btg).transpose()?,
            used: balance.used.as_ref().map(btg).transpose()?,
            overdraft: balance.overdraft.as_ref().map(btg).transpose()?,
            booked_at: balance.booked_at.map(|(date, time)| Tsp { date, time }),
            seizable: balance.seizable.as_ref().map(btg).transpose()?,
        })
    }
}

/// `amount` as a balance of the day (and time) of `balance`.
fn sdo(amount: &Amount, balance: &MockBalance) -> Result<Sdo, EncodeError> {
    let sign = if amount.value.is_negative() { CreditDebit::Debit } else { CreditDebit::Credit };
    Ok(Sdo { sign, amount: btg(amount)?, date: balance.date, time: balance.time })
}
