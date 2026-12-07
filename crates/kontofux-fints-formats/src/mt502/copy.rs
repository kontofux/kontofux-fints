//! Reading the copy of an order, an MT 502 "(erweitert)" with `/COPY`
//! [Datenformate C.1.2, Messages C.4.2.2.3].

use super::codes::{ORDER_TYPES, SESSIONS, SPECIAL_CONDITIONS, VALIDITIES, is_bank_code};
use crate::diag::{DiagnosticKind, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::security::{account, security};
use crate::mt5xx::trade::side;
use crate::mt5xx::values::{date, price};
use crate::mt5xx::{Context, Item, malformed};
use crate::securities::{
    DepotAccount, OrderCopy, OrderPrice, OrderTransaction, OrderType, PriceValue, Quantity, SecurityId, Side,
    SpecialCondition, TradingSession, Validity, Venue,
};
use crate::types::Date;

/// One message. Without sequence A or B, the side, the depot, the quantity
/// or the security it is [`ReadError::Malformed`].
pub(super) fn copy(message: &Block<'_>, cx: &mut Context<'_>) -> Result<OrderCopy, ReadError> {
    let transaction = general(message, cx)?;
    let block = message.first("ORDRDET").ok_or_else(|| malformed(":16R:ORDRDET", message.line))?;
    for other in message.blocks.iter().filter(|other| !matches!(other.name, "GENL" | "ORDRDET")) {
        cx.unknown_block(other);
    }
    let mut fields = Fields::default();
    for field in &block.fields {
        fields.take(&Item::of(field), cx);
    }
    for inner in &block.blocks {
        match inner.name {
            "PRIC" => fields.prices.extend(prices(inner, cx)),
            "TRADPRTY" => fields.parties = Some(parties(inner, cx)),
            _ => cx.unknown_block(inner),
        }
    }
    fields.finish(block, transaction, cx)
}

/// Sequence A `GENL`: the function `:23G:NEWM/COPY` (a message without
/// `/COPY` is no copy: read and reported) and the transaction type.
fn general(message: &Block<'_>, cx: &mut Context<'_>) -> Result<Option<OrderTransaction>, ReadError> {
    let block = message.first("GENL").ok_or_else(|| malformed(":16R:GENL", message.line))?;
    let (mut transaction, mut function) = (None, false);
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":20C:", "SEME") => {}
            (":23G:", _) => {
                function = true;
                if item.value.trim() != "NEWM/COPY" {
                    cx.report_at(DiagnosticKind::Structure, &item);
                }
            }
            (":22F:", "TRTR") => {
                transaction = match item.value.trim() {
                    "TRAD" => Some(OrderTransaction::Trade),
                    "SUBS" => Some(OrderTransaction::Subscription),
                    _ => {
                        cx.report_at(DiagnosticKind::UnknownCode, &item);
                        None
                    }
                }
            }
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    if !function {
        cx.report(DiagnosticKind::MissingField, block.line, ":23G:");
    }
    Ok(transaction)
}

/// One block B1 `PRIC`: its price with the qualifier `LIMI`, `STOP` or
/// `DEAL`.
fn prices(block: &Block<'_>, cx: &mut Context<'_>) -> Vec<(String, OrderPrice)> {
    let mut prices = Vec::new();
    for field in &block.fields {
        let item = Item::of(field);
        let read = match (item.tag, item.qualifier) {
            (":90A:" | ":90B:", "LIMI" | "STOP" | "DEAL") => item.option().and_then(|option| price(option, item.value)),
            _ => {
                cx.unknown(&item);
                continue;
            }
        };
        let Some(read) = read else {
            cx.report_at(DiagnosticKind::InvalidAmount, &item);
            continue;
        };
        if read.percent_in_option_b {
            cx.report_at(DiagnosticKind::Structure, &item);
        }
        let price = match read.value {
            PriceValue::Percent(percent) => OrderPrice::Percent(percent),
            PriceValue::Amount(amount) => OrderPrice::Amount(amount),
        };
        prices.push((item.qualifier.to_owned(), price));
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    prices
}

/// Subsequence B2 `TRADPRTY`.
#[derive(Debug, Default)]
struct Parties {
    account_bank: Option<String>,
    depot: Option<DepotAccount>,
    cash_account: Option<DepotAccount>,
    contact: Option<String>,
    depot_key: Option<String>,
    incentive: Option<String>,
}

fn parties(block: &Block<'_>, cx: &mut Context<'_>) -> Parties {
    let mut parties = Parties::default();
    let text = |item: &Item<'_, '_>| Some(item.value.trim().to_owned()).filter(|text| !text.is_empty());
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":95R:", "INVE") => {
                // The bank code is a German one, "DEBL".
                if item.issuer != "DEBL" {
                    cx.report_at(DiagnosticKind::UnknownCode, &item);
                }
                parties.account_bank = text(&item);
            }
            (":97A:", "SAFE") => parties.depot = account(item.value),
            (":97A:", "CASH") => parties.cash_account = account(item.value),
            (":70C:", "PACO") => parties.contact = text(&item),
            (":70C:", "SKDE") => parties.depot_key = text(&item),
            (":70C:", "INCE") => parties.incentive = text(&item),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    parties
}

/// The fields of sequence B, collected in document order.
#[derive(Debug, Default)]
struct Fields {
    venue: Option<Venue>,
    prices: Vec<(String, OrderPrice)>,
    side: Option<Side>,
    session: Option<TradingSession>,
    /// The codes of `:22F::TOOR/`, in order.
    limits: Vec<(String, u32)>,
    validity: Option<Validity>,
    expiry: Option<Date>,
    parties: Option<Parties>,
    quantity: Option<Quantity>,
    peak: Option<(Quantity, u32)>,
    original_quantity: Option<Quantity>,
    security: Option<SecurityId>,
}

impl Fields {
    fn take(&mut self, item: &Item<'_, '_>, cx: &mut Context<'_>) {
        let code = item.value.trim();
        match (item.tag, item.qualifier) {
            (":94B:", "TRAD") => self.venue = venue(item, cx),
            (":22H:", "BUSE") => self.side = side(code),
            (":22F:", "TRSE") => {
                self.session = SESSIONS.iter().find(|(_, known)| *known == code).map(|(session, _)| *session);
                if self.session.is_none() {
                    cx.report_at(DiagnosticKind::UnknownCode, item);
                }
            }
            (":22F:", "TOOR") => self.limits.push((code.to_owned(), item.line)),
            (":22F:", "TILI") => self.validity = validity(item, cx),
            (":22H:", "PAYM") => {}
            (":98A:", "EXPI") => {
                self.expiry = date(item.value);
                if self.expiry.is_none() {
                    cx.report_at(DiagnosticKind::InvalidDate, item);
                }
            }
            (":36B:", "ORDR") => self.quantity = cx.quantity(item),
            (":36B:", "MAXF") => self.peak = cx.quantity(item).map(|peak| (peak, item.line)),
            (":36B:", "ORDU") => self.original_quantity = cx.quantity(item),
            (":35B:", _) => self.security = Some(security(item, cx)),
            _ => cx.unknown(item),
        }
    }

    fn finish(
        self,
        block: &Block<'_>,
        transaction: Option<OrderTransaction>,
        cx: &mut Context<'_>,
    ) -> Result<OrderCopy, ReadError> {
        let line = block.line;
        let parties = self.parties.ok_or_else(|| malformed(":16R:TRADPRTY", line))?;
        let (order_type, special) = limits(&self.limits, &self.prices, self.peak, line, cx);
        Ok(OrderCopy {
            transaction,
            side: self.side.ok_or_else(|| malformed(":22H::BUSE", line))?,
            venue: self.venue,
            session: self.session,
            order_type,
            deal_price: self.prices.iter().find(|(qualifier, _)| qualifier == "DEAL").map(|(_, price)| *price),
            special,
            validity: self.validity,
            expiry: self.expiry,
            account_bank: parties.account_bank,
            depot: parties.depot.ok_or_else(|| malformed(":97A::SAFE", line))?,
            cash_account: parties.cash_account,
            contact: parties.contact,
            depot_key: parties.depot_key,
            incentive: parties.incentive,
            quantity: self.quantity.ok_or_else(|| malformed(":36B::ORDR", line))?,
            original_quantity: self.original_quantity,
            security: self.security.ok_or_else(|| malformed(":35B:", line))?,
        })
    }
}

/// `:94B::TRAD//EXCH/XFRA`, `:94B::TRAD//OTCO[/name]`,
/// `:94B::TRAD/ZEKR/FREE[/MIC]`.
fn venue(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<Venue> {
    let (code, text) = item.value.split_once('/').unwrap_or((item.value, ""));
    let text = Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    let venue = match code {
        "EXCH" => text.map(Venue::Exchange),
        "OTCO" => Some(Venue::OverTheCounter(text)),
        "FREE" => Some(Venue::BestExecution(text)),
        _ => None,
    };
    if venue.is_none() {
        cx.report_at(DiagnosticKind::UnknownCode, item);
    }
    venue
}

/// `:22F::TILI/`: a standard code, or a bank's own code.
fn validity(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<Validity> {
    let code = item.value.trim();
    let standard = VALIDITIES.iter().find(|(_, known)| *known == code).map(|(validity, _)| validity.clone());
    let validity = standard.or_else(|| {
        is_bank_code(code, VALIDITIES.iter().map(|(_, code)| *code)).then(|| Validity::BankSpecific(code.to_owned()))
    });
    if validity.is_none() {
        cx.report_at(DiagnosticKind::UnknownCode, item);
    }
    validity
}

/// The kind of limit and the special condition from the codes of
/// `:22F::TOOR/` and the prices of B1. A standard code says which of the
/// two a field is; a bank's own code is the kind of limit if that is still
/// open, else the special condition. Prices that do not fit the kind of
/// limit leave it absent (`Structure`), unless a deal price takes the place
/// of the limit ("LIMI bzw. DEAL").
fn limits(
    codes: &[(String, u32)],
    prices: &[(String, OrderPrice)],
    peak: Option<(Quantity, u32)>,
    line: u32,
    cx: &mut Context<'_>,
) -> (Option<OrderType>, Option<SpecialCondition>) {
    let (mut kind, mut special) = (None, None);
    for (code, line) in codes {
        let is_special =
            SPECIAL_CONDITIONS.contains(&code.as_str()) || (!ORDER_TYPES.contains(&code.as_str()) && kind.is_some());
        let slot = if is_special { &mut special } else { &mut kind };
        if slot.replace((code.as_str(), *line)).is_some() {
            cx.report(DiagnosticKind::Structure, *line, ":22F::TOOR");
        }
    }
    let limits: Vec<(&str, OrderPrice)> = prices
        .iter()
        .filter(|(qualifier, _)| qualifier != "DEAL")
        .map(|(qualifier, price)| (qualifier.as_str(), *price))
        .collect();
    let order_type = kind.and_then(|(code, line)| {
        let read = order_type(code, &limits);
        let deal_instead = limits.is_empty() && prices.iter().any(|(qualifier, _)| qualifier == "DEAL");
        if read.is_none() && !deal_instead {
            cx.report(DiagnosticKind::Structure, line, ":22F::TOOR");
        }
        read
    });
    if kind.is_none() {
        cx.report(DiagnosticKind::MissingField, line, ":22F::TOOR");
    }
    let special = special.and_then(|(code, line)| special_condition(code, peak, line, cx));
    if let (Some((_, line)), false) = (peak, matches!(special, Some(SpecialCondition::Iceberg { .. }))) {
        // "darf nur bei Iceberg-Order (B:22F:TOOR = ICEB) belegt werden".
        cx.report(DiagnosticKind::Structure, line, ":36B::MAXF");
    }
    (order_type, special)
}

/// The kind of limit `code` with the prices `limits` in the positions of
/// [Datenformate C.1.2]; `None` where they do not fit.
fn order_type(code: &str, limits: &[(&str, OrderPrice)]) -> Option<OrderType> {
    Some(match (code, limits) {
        ("MAKT", []) => OrderType::Market,
        ("LMTO", [("LIMI", limit)]) => OrderType::Limit(*limit),
        ("STOP", [("LIMI", stop)]) => OrderType::Stop(*stop),
        ("MTLO", [("LIMI", limit)]) => OrderType::MarketToLimit(*limit),
        ("STLI", [("LIMI", limit), ("STOP", stop)]) => OrderType::StopLimit { limit: *limit, stop: *stop },
        ("OCOO", [("STOP", stop), ("LIMI", limit)]) => {
            OrderType::OneCancelsOther { stop_limit: None, stop: *stop, limit: *limit }
        }
        ("OCOO", [("LIMI", first), ("STOP", stop), ("LIMI", limit)]) => {
            OrderType::OneCancelsOther { stop_limit: Some(*first), stop: *stop, limit: *limit }
        }
        ("TRST", [("STOP", stop), ("LIMI", distance)]) => {
            OrderType::TrailingStop { limit_offset: None, stop: *stop, distance: *distance }
        }
        ("TRST", [("LIMI", first), ("STOP", stop), ("LIMI", distance)]) => {
            OrderType::TrailingStop { limit_offset: Some(*first), stop: *stop, distance: *distance }
        }
        (code, []) if is_bank_code(code, ORDER_TYPES.into_iter()) => {
            OrderType::BankSpecific { code: code.to_owned(), limit: None }
        }
        (code, [("LIMI", limit)]) if is_bank_code(code, ORDER_TYPES.into_iter()) => {
            OrderType::BankSpecific { code: code.to_owned(), limit: Some(*limit) }
        }
        _ => return None,
    })
}

/// The special condition `code`; an iceberg needs its peak
/// (`:36B::MAXF//`).
fn special_condition(
    code: &str,
    peak: Option<(Quantity, u32)>,
    line: u32,
    cx: &mut Context<'_>,
) -> Option<SpecialCondition> {
    let special = match code {
        "ALNO" => SpecialCondition::AllOrNone,
        "CARE" => SpecialCondition::Carefully,
        "XBST" => SpecialCondition::XetraBest,
        "ICEB" => match peak {
            Some((peak, _)) => SpecialCondition::Iceberg { peak },
            None => {
                cx.report(DiagnosticKind::MissingField, line, ":36B::MAXF");
                return None;
            }
        },
        code if is_bank_code(code, SPECIAL_CONDITIONS.into_iter()) => SpecialCondition::BankSpecific(code.to_owned()),
        _ => {
            cx.report(DiagnosticKind::UnknownCode, line, ":22F::TOOR");
            return None;
        }
    };
    Some(special)
}
