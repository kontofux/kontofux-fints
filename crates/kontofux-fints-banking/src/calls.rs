//! The starts of the facade's simple calls: one request, or one listing
//! across its pages, in the open dialog. Both `Bank`s use them.

use kontofux_fints::op::{
    Accounts, Balance, DebitBatches, DebitScheme, ExemptionOrders, InstantStatus, ReturnableDebit, ReturnableDebits,
    ScheduledDebits, ScheduledTransfers, StandingOrders, StatementOverview, TrustedPayees,
};
use kontofux_fints::state::Account;
use kontofux_fints::types::OrderId;

use crate::entries;
use crate::error::Error;
use crate::listed;
use crate::pages::List;
use crate::period::Period;
use crate::plan::{Call, Need, Request, Start};

/// The user's SEPA accounts (`HKSPA`), all pages.
pub(crate) fn accounts(max_pages: u32) -> Result<Start<Accounts>, Error> {
    List::start(Accounts::all(), max_pages)
}

/// The balances of `account`.
pub(crate) fn balance(account: &Account) -> Result<Start<Balance>, Error> {
    one(Balance::of(account))
}

/// The overview of the electronic statements of `account` (`HKKAU`).
pub(crate) fn statement_overview(account: &Account, max_pages: u32) -> Result<Start<StatementOverview>, Error> {
    List::start(StatementOverview::of(account), max_pages)
}

/// The status of the instant payment `order_id` from `account` (`HKIPS`).
pub(crate) fn instant_status(account: &Account, order_id: &OrderId) -> Result<Start<InstantStatus>, Error> {
    one(InstantStatus::of(account, order_id))
}

/// The pending scheduled transfers of `account` (`HKCSB`), each with what
/// it pays.
pub(crate) fn scheduled_transfers(account: &Account, max_pages: u32) -> Result<Start<ScheduledTransfers>, Error> {
    List::start_with(ScheduledTransfers::of(account), max_pages, |items| {
        items.into_iter().map(listed::scheduled_transfer).collect()
    })
}

/// The standing orders of `account` (`HKCDB`), each with what it pays.
pub(crate) fn standing_orders(account: &Account, max_pages: u32) -> Result<Start<StandingOrders>, Error> {
    List::start_with(StandingOrders::of(account), max_pages, |items| {
        items.into_iter().map(listed::standing_order).collect()
    })
}

/// The pending single direct debits of `account` in `scheme` collected in
/// `period` (`HKDBS`, `HKBBS`).
pub(crate) fn scheduled_debits(
    account: &Account,
    scheme: DebitScheme,
    period: Period,
    max_pages: u32,
) -> Result<Start<ScheduledDebits>, Error> {
    let mut request = ScheduledDebits::of(account);
    if scheme == DebitScheme::B2b {
        request = request.b2b();
    }
    if let Some(from) = period.from() {
        request = request.since(from);
    }
    if let Some(to) = period.to() {
        request = request.until(to);
    }
    List::start(request, max_pages)
}

/// The pending batches of direct debits of `account` in `scheme` collected
/// in `period` (`HKDMB`, `HKBMB`).
pub(crate) fn debit_batches(
    account: &Account,
    scheme: DebitScheme,
    period: Period,
    max_pages: u32,
) -> Result<Start<DebitBatches>, Error> {
    let mut request = DebitBatches::of(account);
    if scheme == DebitScheme::B2b {
        request = request.b2b();
    }
    if let Some(from) = period.from() {
        request = request.since(from);
    }
    if let Some(to) = period.to() {
        request = request.until(to);
    }
    List::start(request, max_pages)
}

/// The direct debits of `account` that can be returned, booked in `period`
/// (`HKDSB`), each with the debited account as `account` names it, which
/// the return needs with its BIC.
pub(crate) fn returnable_debits(
    account: &Account,
    period: Period,
    max_pages: u32,
) -> Result<Start<ReturnableDebits>, Error> {
    let mut request = ReturnableDebits::of(account);
    if let Some(from) = period.from() {
        request = request.since(from);
    }
    if let Some(to) = period.to() {
        request = request.until(to);
    }
    let asked = account.reference().clone();
    let known =
        move |debits: Vec<ReturnableDebit>| debits.into_iter().map(|debit| debit.with_known_account(&asked)).collect();
    List::start_with(request, max_pages, known)
}

/// The user's trusted payees (`HKPWB`).
pub(crate) fn trusted_payees(account: &Account, max_pages: u32) -> Result<Start<TrustedPayees>, Error> {
    entries::trusted_payees(TrustedPayees::of(account), max_pages)
}

/// The user's exemption orders valid in `years` (`HKFRD`).
pub(crate) fn exemption_orders(years: &[u16], max_pages: u32) -> Result<Start<ExemptionOrders>, Error> {
    entries::exemption_orders(ExemptionOrders::all().in_years(years.iter().copied()), max_pages)
}

/// `op` alone in the open dialog: a request, a deletion, a cancellation.
pub(crate) fn one<O: Request>(op: O) -> Result<Start<O>, Error> {
    let plan = O::alone().ok_or(Error::Busy)?;
    Ok(Start { need: Need::Open, plan, call: Call::Execute(op) })
}
