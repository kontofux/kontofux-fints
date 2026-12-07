//! Sequence B `FIN` of an MT 535, one position, with its sub-balances
//! B1 `SUBBAL` [Datenformate C.4].

use super::details;
use crate::diag::{DiagnosticKind, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::security::{PriceFields, security};
use crate::mt5xx::values::{days, exchange_rate, quantity_kind, signed_amount, signed_money, sum};
use crate::mt5xx::{Context, Item, malformed};
use crate::securities::{Position, Quantity, SecurityId, SubBalance, SubBalanceKind};
use crate::types::Amount;

/// The fields of a position, collected in document order.
#[derive(Debug, Default)]
struct Fields {
    security: Option<SecurityId>,
    price: PriceFields,
    /// `:93B::AGGR//` with its line; `Some(None)` where it cannot be read.
    total: Option<Option<(Quantity, u32)>>,
    accrued_days: Option<i32>,
    market_values: Vec<Amount>,
    accrued_interest: Vec<Amount>,
    exchange_rate: Option<crate::securities::ExchangeRate>,
    details: Option<crate::securities::PositionDetails>,
}

/// One position. Without its security it is [`ReadError::Malformed`];
/// without a total that can be read it is left out (`None`) and recorded
/// as unreadable, so that its statement says it is incomplete.
pub(super) fn position(block: &Block<'_>, cx: &mut Context<'_>) -> Result<Option<Position>, ReadError> {
    let mut fields = Fields::default();
    for field in &block.fields {
        fields.take(&Item::of(field), cx);
    }
    let (mut sub_balances, mut dropped) = (Vec::new(), false);
    for inner in &block.blocks {
        match inner.name {
            "SUBBAL" => match sub_balance(inner, cx) {
                Some(sub) => sub_balances.push(sub),
                None => dropped = true,
            },
            _ => cx.unknown_block(inner),
        }
    }
    let security = fields.security.ok_or_else(|| malformed(":35B:", block.line))?;
    let Some(total) = fields.total else {
        cx.unreadable(DiagnosticKind::MissingField, block.line, ":93B::AGGR");
        return Ok(None);
    };
    let Some((total, line)) = total else {
        cx.unreadable(DiagnosticKind::InvalidAmount, block.line, ":93B::AGGR");
        return Ok(None);
    };
    if sub_balances.is_empty() && !dropped {
        cx.report(DiagnosticKind::MissingField, block.line, ":16R:SUBBAL");
    }
    if !dropped {
        check_total(total, &sub_balances, line, cx);
    }
    Ok(Some(Position {
        security,
        price: fields.price.finish(),
        total,
        sub_balances,
        accrued_days: fields.accrued_days,
        market_values: fields.market_values,
        accrued_interest: fields.accrued_interest,
        exchange_rate: fields.exchange_rate,
        details: fields.details,
    }))
}

/// Reports a total that is not the sum of its sub-balances: "Die Stückzahl
/// muss der Summe der Untersalden aus Feld B1:93C: entsprechen". Not
/// checked where a sub-balance was dropped (that was reported).
fn check_total(total: Quantity, sub_balances: &[SubBalance], line: u32, cx: &mut Context<'_>) {
    if !sub_balances.is_empty() && sum(sub_balances.iter().map(|sub| sub.quantity.value)) != Some(total.value) {
        cx.report(DiagnosticKind::Structure, line, ":93B::AGGR");
    }
}

impl Fields {
    fn take(&mut self, item: &Item<'_, '_>, cx: &mut Context<'_>) {
        if self.price.take(item, cx) {
            return;
        }
        match (item.tag, item.qualifier) {
            (":35B:", _) => self.security = Some(security(item, cx)),
            (":93B:", "AGGR") => self.total = Some(cx.quantity(item).map(|quantity| (quantity, item.line))),
            (":99A:", "DAAC") => self.accrued_days = cx.number(item, days),
            (":19A:", "HOLD") => self.market_values.extend(cx.number(item, signed_money)),
            (":19A:", "ACRU") => self.accrued_interest.extend(cx.number(item, signed_money)),
            (":92B:", "EXCH") => self.exchange_rate = cx.number(item, exchange_rate),
            (":70E:", "HOLD") => self.details = Some(details::position(item, cx)),
            _ => cx.unknown(item),
        }
    }
}

/// One sub-balance; `None` (reported) where its `:93C:` is missing or
/// cannot be read.
fn sub_balance(block: &Block<'_>, cx: &mut Context<'_>) -> Option<SubBalance> {
    let (mut balance, mut seen) = (None, false);
    let (mut country, mut details) = (None, None);
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":93C:", _) => (seen, balance) = (true, sub_balance_value(&item, cx)),
            (":94C:", "SAFE") => country = Some(item.value.trim().to_owned()).filter(|country| !country.is_empty()),
            (":70C:", "SUBB") => details = Some(details::sub_balance(&item, cx)),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    if !seen {
        cx.report(DiagnosticKind::MissingField, block.line, ":93C:");
    }
    let (kind, available, quantity) = balance?;
    Some(SubBalance { kind, available, quantity, safekeeping_country: country, details })
}

/// `:93C::TAVI//UNIT/AVAI/100,`: qualifier, kind of quantity, whether it
/// is available, the signed quantity.
fn sub_balance_value(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<(SubBalanceKind, bool, Quantity)> {
    let kind = sub_balance_kind(item.qualifier).unwrap_or_else(|| {
        cx.report_at(DiagnosticKind::UnknownCode, item);
        SubBalanceKind::Other
    });
    let mut parts = item.value.splitn(3, '/');
    let (unit, availability, number) = (parts.next(), parts.next(), parts.next());
    let unit = unit.and_then(quantity_kind);
    let available = match availability {
        Some("AVAI") => Some(true),
        Some("NAVL") => Some(false),
        _ => None,
    };
    let (Some(unit), Some(available)) = (unit, available) else {
        cx.report_at(DiagnosticKind::UnknownCode, item);
        return None;
    };
    let Some(value) = number.and_then(signed_amount) else {
        cx.report_at(DiagnosticKind::InvalidAmount, item);
        return None;
    };
    Some((kind, available, Quantity::new(unit, value)))
}

fn sub_balance_kind(qualifier: &str) -> Option<SubBalanceKind> {
    Some(match qualifier {
        "BLOK" => SubBalanceKind::Blocked,
        "BORR" => SubBalanceKind::Borrowed,
        "COLI" => SubBalanceKind::CollateralIn,
        "COLO" => SubBalanceKind::CollateralOut,
        "LOAN" => SubBalanceKind::OnLoan,
        "NOMI" => SubBalanceKind::Nominee,
        "PECA" => SubBalanceKind::PendingCorporateAction,
        "PEND" => SubBalanceKind::PendingDelivery,
        "PENR" => SubBalanceKind::PendingReceipt,
        "REGO" => SubBalanceKind::OutForRegistration,
        "RSTR" => SubBalanceKind::Restricted,
        "SPOS" => SubBalanceKind::OffExchange,
        "TAVI" => SubBalanceKind::TotalAvailable,
        "TRAN" => SubBalanceKind::InTransfer,
        _ => return None,
    })
}
