//! Sequence B `FIN` of an MT 536, one security with its balances and its
//! transactions B1 `TRAN` with their details B1b `TRANSDET` [Datenformate
//! C.5].

use crate::diag::{DiagnosticKind, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::security::{PriceFields, security};
use crate::mt5xx::values::{days, signed_money};
use crate::mt5xx::{Context, Item, malformed};
use crate::securities::{
    BalanceTiming, SecurityBalance, SecurityMovements, SecurityTransaction, SettlementDirection, TransactionIndicator,
};

/// One security. Without its `:35B:` it is [`ReadError::Malformed`].
pub(super) fn movements(block: &Block<'_>, cx: &mut Context<'_>) -> Result<SecurityMovements, ReadError> {
    let (mut security_id, mut price, mut balances) = (None, PriceFields::default(), Vec::new());
    for field in &block.fields {
        let item = Item::of(field);
        if price.take(&item, cx) {
            continue;
        }
        match item.tag {
            ":35B:" => security_id = Some(security(&item, cx)),
            ":93B:" => balances.extend(balance(&item, cx)),
            _ => cx.unknown(&item),
        }
    }
    let mut transactions = Vec::new();
    for inner in &block.blocks {
        match inner.name {
            "TRAN" => transactions.extend(transaction(inner, cx)?),
            _ => cx.unknown_block(inner),
        }
    }
    let security = security_id.ok_or_else(|| malformed(":35B:", block.line))?;
    Ok(SecurityMovements { security, price: price.finish(), balances, transactions })
}

/// `:93B::FIOP//UNIT/200,`: a balance before or after; one of another
/// qualifier or that cannot be read is reported and left out.
fn balance(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<SecurityBalance> {
    let timing = match item.qualifier {
        "FIOP" => BalanceTiming::FirstOpening,
        "INOP" => BalanceTiming::IntermediateOpening,
        "FICL" => BalanceTiming::FinalClosing,
        "INCL" => BalanceTiming::IntermediateClosing,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            return None;
        }
    };
    Some(SecurityBalance { timing, quantity: cx.quantity(item)? })
}

/// Sequence B1 `TRAN`: its link B1a is constant; its details B1b are the
/// transaction, which counts as an entry. A B1 without B1b, or whose
/// details cannot be read, is left out and recorded as unreadable.
fn transaction(block: &Block<'_>, cx: &mut Context<'_>) -> Result<Option<SecurityTransaction>, ReadError> {
    let mut details = None;
    for field in &block.fields {
        cx.unknown(&Item::of(field));
    }
    for inner in &block.blocks {
        match inner.name {
            "LINK" => {}
            "TRANSDET" if details.is_none() => {
                cx.entry()?;
                details = Some(transaction_details(inner, cx));
            }
            _ => cx.unknown_block(inner),
        }
    }
    match details.flatten() {
        Some(details) => Ok(Some(details)),
        None => {
            cx.unreadable(DiagnosticKind::MissingField, block.line, ":16R:TRANSDET");
            Ok(None)
        }
    }
}

/// The fields of B1b, collected in document order.
#[derive(Debug, Default)]
struct Details {
    quantity: Option<Option<crate::securities::Quantity>>,
    accrued_days: Option<i32>,
    amount: Option<crate::types::Amount>,
    accrued_interest: Option<crate::types::Amount>,
    indicator: Option<TransactionIndicator>,
    direction: Option<Option<SettlementDirection>>,
    trade_date: Option<Option<crate::securities::Timestamp>>,
    settlement_date: Option<crate::securities::Timestamp>,
    reversal: bool,
    narrative: Vec<String>,
}

/// Sequence B1b `TRANSDET`. Without a quantity or a direction that can be
/// read the transaction would be guessed: it is reported and left out.
fn transaction_details(block: &Block<'_>, cx: &mut Context<'_>) -> Option<SecurityTransaction> {
    let mut details = Details::default();
    for field in &block.fields {
        details.take(&Item::of(field), cx);
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    let mut missing = |field: &str| cx.report(DiagnosticKind::MissingField, block.line, field);
    if details.quantity.is_none() {
        missing(":36B::PSTA");
    }
    if details.indicator.is_none() {
        missing(":22F::TRAN");
    }
    if details.direction.is_none() {
        missing(":22H::REDE");
    }
    if details.trade_date.is_none() {
        missing(":98a::ESET");
    }
    Some(SecurityTransaction {
        quantity: details.quantity.flatten()?,
        accrued_days: details.accrued_days,
        amount: details.amount,
        accrued_interest: details.accrued_interest,
        indicator: details.indicator.unwrap_or(TransactionIndicator::Other),
        direction: details.direction.flatten()?,
        trade_date: details.trade_date.flatten(),
        settlement_date: details.settlement_date,
        reversal: details.reversal,
        narrative: details.narrative,
    })
}

impl Details {
    fn take(&mut self, item: &Item<'_, '_>, cx: &mut Context<'_>) {
        match (item.tag, item.qualifier) {
            (":36B:", "PSTA") => self.quantity = Some(cx.quantity(item)),
            (":99A:", "DAAC") => self.accrued_days = cx.number(item, days),
            (":19A:", "PSTA") => self.amount = cx.number(item, signed_money),
            (":19A:", "ACRU") => self.accrued_interest = cx.number(item, signed_money),
            (":22F:", "TRAN") => self.indicator = Some(indicator(item, cx)),
            (":22H:", "REDE") => self.direction = Some(direction(item, cx)),
            (":22H:", "PAYM") => {}
            (":98A:" | ":98C:", "ESET") => self.trade_date = Some(cx.timestamp(item)),
            (":98A:" | ":98C:", "SETT") => self.settlement_date = cx.timestamp(item),
            (":25D:", "MOVE") => match item.value.trim() {
                "REVE" => self.reversal = true,
                _ => cx.report_at(DiagnosticKind::UnknownCode, item),
            },
            (":70E:", "TRDE") => self.narrative = item.text(),
            _ => cx.unknown(item),
        }
    }
}

/// `:22F::TRAN//`: `BOLE`, `COLL`, `CORP`, `SETT`; another code is kept as
/// `Other` and reported.
fn indicator(item: &Item<'_, '_>, cx: &mut Context<'_>) -> TransactionIndicator {
    match item.value.trim() {
        "BOLE" => TransactionIndicator::BorrowingLending,
        "COLL" => TransactionIndicator::Collateral,
        "CORP" => TransactionIndicator::CorporateAction,
        "SETT" => TransactionIndicator::Settlement,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            TransactionIndicator::Other
        }
    }
}

/// `:22H::REDE//`: `RECE` or `DELI`; another code is reported.
fn direction(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<SettlementDirection> {
    match item.value.trim() {
        "RECE" => Some(SettlementDirection::Receipt),
        "DELI" => Some(SettlementDirection::Delivery),
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            None
        }
    }
}
