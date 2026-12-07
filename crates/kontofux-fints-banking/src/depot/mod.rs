//! Depots in banking terms: what a depot holds and what moved in it as
//! typed values, and the states of its orders [Messages C.4].
//!
//! | The application says | The facade does |
//! |---|---|
//! | [`Bank::depots`](crate::blocking::Bank::depots) | lists the accounts of the user parameter data that permit the depot statement (`HKWPD`); nothing is sent |
//! | [`Bank::holdings`](crate::blocking::Bank::holdings) for a depot | requests the statement of holdings, follows touchdown points, joins the MT 535 fragments and reads them into [`Holdings`] |
//! | [`Bank::depot_transactions`](crate::blocking::Bank::depot_transactions) for a depot and a [`Period`] | the same for MT 536, into [`DepotActivity`] |
//! | [`Bank::securities_orders`](crate::blocking::Bank::securities_orders) for a depot | the states of its orders, all pages, with a copy of each order where the bank allows it |
//!
//! A copy of an order (`SecuritiesOrderState::order_copy`, an MT 502 with
//! `:23G:NEWM/COPY` [Messages C.4.2.2.3]) is read with
//! `formats::bridge::read_order_copies`; the execution notice and the
//! settlement of a state with `read_execution_notices` and
//! `read_settlements`.
//!
//! # Why no orders from plain fields
//!
//! The facade writes payment documents from plain fields; it does not do so
//! for securities orders, and offers neither orders, changes nor
//! cancellations. A securities order is not a payment with other fields:
//!
//! - the order document is an MT 502 "(erweitert)" [Messages C.4.1.2.3]
//!   whose fields (exchange, limits, validity, the depot key of the
//!   position to sell) depend on the security's master data and the bank's
//!   parameters: `kontofux-fints-formats` writes it from typed values
//!   ([`formats::securities::Order`](crate::formats::securities::Order),
//!   [`formats::mt502`](crate::formats::mt502)), and its bridge makes it
//!   the protocol library's operation with the same depot
//!   ([`formats::bridge::securities_order`](crate::formats::bridge::securities_order)),
//!   but choosing those values is the application's;
//! - the law puts the user in the loop at points a single call cannot
//!   hide: the key information document and the sales prospectus before
//!   the TAN, "important information" the bank may send back with the order
//!   (3060, "Erneutes Senden erforderlich") that the user must read and
//!   confirm before the order is sent again, appropriateness warnings
//!   [Messages C.4 "Best Execution", "Angemessenheit", "OGAW-IV"].
//!
//! An application that places orders runs the protocol library's
//! operations in the facade's dialog with
//! [`Bank::execute`](crate::blocking::Bank::execute):
//! `SecuritiesOrder`, `ChangeSecuritiesOrder`, `CancelSecuritiesOrder`,
//! which make each of these steps a value it shows the user. The execution
//! notice (MT 513) and settlement (MT 515) of a receipt are read with
//! `formats::bridge::read_execution_notices` and `read_settlements`.

mod swift;

use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{
    DepotStatement, DepotStatementPage, DepotTransactions, DepotTransactionsPage, SecuritiesOrders,
};
use kontofux_fints::state::{AccessState, Account};
use kontofux_fints_formats::securities::{
    HoldingsStatement, Position, SecurityId, SecurityTransaction, Timestamp, TransactionStatement,
};
use kontofux_fints_formats::{Amount, Decimal, Diagnostic, Limits, mt535, mt536};

use self::swift::Swift;
use crate::error::{Error, Gap};
use crate::pages::{List, Pages};
use crate::period::Period;
use crate::plan::{Call, Need, Plan, Request, Start, Steps, Turn, sealed};

/// The request segment of the depot statement, which marks a depot in the
/// user parameter data.
const DEPOT_SEGMENT: kontofux_fints::types::SegmentId = kontofux_fints::types::SegmentId::from_static("HKWPD");

/// The user's depots: the accounts of the user parameter data that permit
/// the depot statement (`HKWPD`) [Formals E.3].
pub(crate) fn depots(state: &AccessState) -> Vec<Account> {
    let Some(user) = state.user() else { return Vec::new() };
    user.accounts().iter().filter(|account| account.permits(DEPOT_SEGMENT)).cloned().collect()
}

/// `holdings` of `depot`.
pub(crate) fn holdings(depot: &Account, limits: Limits, max_pages: u32) -> Result<Start<DepotStatement>, Error> {
    let request = DepotStatement::of(depot.reference().clone());
    let (pages, first) = Pages::start(request, max_pages, Swift::new(limits))?;
    Ok(Start::new(Need::Open, HoldingsSteps { pages: Some(pages) }, Call::Execute(first)))
}

/// `depot_transactions` of `depot` in `period`.
pub(crate) fn depot_transactions(
    depot: &Account,
    period: Period,
    limits: Limits,
    max_pages: u32,
) -> Result<Start<DepotTransactions>, Error> {
    let mut request = DepotTransactions::of(depot.reference().clone());
    if let Some(from) = period.from() {
        request = request.since(from);
    }
    if let Some(to) = period.to() {
        request = request.until(to);
    }
    let (pages, first) = Pages::start(request, max_pages, Swift::new(limits))?;
    Ok(Start::new(Need::Open, ActivitySteps { pages: Some(pages) }, Call::Execute(first)))
}

/// `securities_orders` of `depot`: with the copy of each order where the
/// bank's parameters allow it ("Orderauskunft gewünscht erlaubt"
/// [Messages C.4.2.2.3]), and with the execution notices and settlements
/// where they exist.
pub(crate) fn securities_orders(
    state: &AccessState,
    depot: &Account,
    max_pages: u32,
) -> Result<Start<SecuritiesOrders>, Error> {
    let mut request = SecuritiesOrders::of(depot.reference().clone()).with_settlements();
    if state.capabilities().securities_order_copies() {
        request = request.with_order_copies();
    }
    List::start(request, max_pages)
}

/// The sum of `amounts` if they are all in one currency; `None` for none,
/// for different currencies or for a sum beyond the range of a decimal.
fn sum(amounts: impl IntoIterator<Item = Amount>) -> Option<Amount> {
    let mut amounts = amounts.into_iter();
    let first = amounts.next()?;
    amounts.try_fold(first, |total, amount| {
        if amount.currency != total.currency {
            return None;
        }
        Some(Amount { value: add(total.value, amount.value)?, currency: total.currency })
    })
}

/// `left + right`, exactly.
fn add(left: Decimal, right: Decimal) -> Option<Decimal> {
    let scale = left.scale().max(right.scale());
    let widen = |value: Decimal| {
        value.mantissa().checked_mul(10_i64.checked_pow(u32::from(scale.checked_sub(value.scale())?))?)
    };
    Decimal::new(widen(left)?.checked_add(widen(right)?)?, scale).ok()
}

/// What a depot holds: the statements of holdings of all pages, read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Holdings {
    pub(crate) statements: Vec<HoldingsStatement>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

impl Holdings {
    /// Every position of every message, in document order.
    pub fn positions(&self) -> impl Iterator<Item = &Position> {
        self.statements.iter().flat_map(HoldingsStatement::positions)
    }

    /// The statements as the bank wrote them, one per MT 535 message.
    pub fn statements(&self) -> &[HoldingsStatement] {
        &self.statements
    }

    /// When the holdings were valued: the date of the first statement.
    pub fn as_of(&self) -> Option<Timestamp> {
        self.statements.first().and_then(HoldingsStatement::as_of)
    }

    /// The value of the depot: the sum of the totals of the messages
    /// (`C:19A::HOLP//`), where all name one currency; `None` for an
    /// unvalued depot or totals in different currencies.
    pub fn total_value(&self) -> Option<Amount> {
        let totals: Vec<Option<Amount>> = self.statements.iter().map(HoldingsStatement::total_value).collect();
        if totals.iter().any(Option::is_none) {
            return None;
        }
        sum(totals.into_iter().flatten())
    }

    /// What the reader noticed and tolerated.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}

/// What moved in a depot in a period: the statements of transactions of
/// all pages, read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DepotActivity {
    pub(crate) statements: Vec<TransactionStatement>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

impl DepotActivity {
    /// Every transaction with its security, in document order.
    pub fn transactions(&self) -> impl Iterator<Item = (&SecurityId, &SecurityTransaction)> {
        self.statements.iter().flat_map(TransactionStatement::transactions)
    }

    /// The statements as the bank wrote them, one per MT 536 message.
    pub fn statements(&self) -> &[TransactionStatement] {
        &self.statements
    }

    /// What the reader noticed and tolerated.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}

/// The plan of `holdings`: the MT 535 fragments of all pages, joined and
/// read after the last.
struct HoldingsSteps {
    pages: Option<Pages<DepotStatement, Swift>>,
}

impl Steps<DepotStatement> for HoldingsSteps {
    fn answer(&mut self, reply: Reply<DepotStatementPage>) -> Result<Turn<DepotStatement>, Error> {
        let pages = self.pages.as_mut().ok_or(Error::Busy)?;
        if let Some(next) = pages.page(reply, |documents, page| documents.push(page.holdings))? {
            return Ok(Turn::Call(Call::Execute(next)));
        }
        let (documents, said) = self.pages.take().ok_or(Error::Busy)?.finish();
        let (statements, diagnostics) = documents.read(mt535::read)?;
        Ok(Turn::Done(said.map(|()| Holdings { statements, diagnostics })))
    }

    fn gaps(&self, value: &Holdings) -> Vec<Gap> {
        unreadable(value.statements.iter().map(|statement| statement.unreadable().len()))
    }
}

/// The plan of `depot_transactions`: as for the holdings, with MT 536.
struct ActivitySteps {
    pages: Option<Pages<DepotTransactions, Swift>>,
}

impl Steps<DepotTransactions> for ActivitySteps {
    fn answer(&mut self, reply: Reply<DepotTransactionsPage>) -> Result<Turn<DepotTransactions>, Error> {
        let pages = self.pages.as_mut().ok_or(Error::Busy)?;
        if let Some(next) = pages.page(reply, |documents, page| documents.push(page.transactions))? {
            return Ok(Turn::Call(Call::Execute(next)));
        }
        let (documents, said) = self.pages.take().ok_or(Error::Busy)?.finish();
        let (statements, diagnostics) = documents.read(mt536::read)?;
        Ok(Turn::Done(said.map(|()| DepotActivity { statements, diagnostics })))
    }

    fn gaps(&self, value: &DepotActivity) -> Vec<Gap> {
        unreadable(value.statements.iter().map(|statement| statement.unreadable().len()))
    }
}

/// The gap of `counts` unreadable items, if any.
fn unreadable(counts: impl Iterator<Item = usize>) -> Vec<Gap> {
    match counts.sum() {
        0 => Vec::new(),
        count => vec![Gap::UnreadableEntries { count }],
    }
}

impl sealed::Sealed for DepotStatement {
    fn alone() -> Option<Plan<Self>> {
        None
    }
}

impl Request for DepotStatement {
    type Value = Holdings;
}

impl sealed::Sealed for DepotTransactions {
    fn alone() -> Option<Plan<Self>> {
        None
    }
}

impl Request for DepotTransactions {
    type Value = DepotActivity;
}
