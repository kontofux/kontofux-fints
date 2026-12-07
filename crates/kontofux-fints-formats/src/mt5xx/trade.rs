//! What the confirmations of an order share [Datenformate C.2, C.3]:
//! sequence A (`GENL`), a partial fill (`PAFILL`), and the trade of
//! sequence C (`ORDRDET` of MT 513, `CONFDET` of MT 515) with its parties
//! and attributes ([`super::attributes`]).

use super::attributes::{attributes, parties};
use super::block::Block;
use super::security::security;
use super::values::{days, price, sum, timestamp};
use super::{Context, Item, malformed};
use crate::diag::{DiagnosticKind, ReadError};
use crate::securities::{
    ConfirmationParties, DealPriceKind, InstrumentAttributes, PartialFill, PriceValue, Quantity, SecurityId, Side,
    Timestamp, Trade, TradeCondition, TradeDate, TradeVenue,
};

/// A mandatory value: absent, unreadable (with where), or read.
pub(crate) type Slot<T> = Option<Result<T, (String, u32)>>;

/// The value of a mandatory `slot`, or the error naming it: `missing`
/// where the message lacks it, the field where it cannot be read.
pub(crate) fn required<T>(slot: Slot<T>, missing: &str, line: u32) -> Result<T, ReadError> {
    match slot {
        Some(Ok(value)) => Ok(value),
        Some(Err((field, line))) => Err(malformed(field, line)),
        None => Err(malformed(missing, line)),
    }
}

/// `item` read with `read`, or where it is when it cannot be read.
pub(crate) fn slot<T>(item: &Item<'_, '_>, read: Option<T>) -> Slot<T> {
    Some(read.ok_or_else(|| (item.location(), item.line)))
}

/// Sequence A `GENL` of a confirmation: the time it was prepared
/// (`:98C::PREP//`); the reference, function, transaction type and the
/// link A1 are constants. Without sequence A the message is no
/// confirmation ([`ReadError::Malformed`]).
pub(crate) fn general(message: &Block<'_>, cx: &mut Context<'_>) -> Result<Option<Timestamp>, ReadError> {
    let block = message.first("GENL").ok_or_else(|| malformed(":16R:GENL", message.line))?;
    let mut prepared = None;
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":98C:" | ":98A:", "PREP") => prepared = cx.timestamp(&item),
            (":20C:", "SEME") | (":23G:", _) | (":22F:", "TRTR") => {}
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        if inner.name != "LINK" {
            cx.unknown_block(inner);
        }
    }
    Ok(prepared)
}

/// A deal price `:90A::DEAL//PRCT/`, `:90B::DEAL//ACTU/`; option B with
/// `PRCT` is read as a percentage and reported.
fn deal_price(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<PriceValue> {
    let read = item.option().and_then(|option| price(option, item.value))?;
    if read.percent_in_option_b {
        cx.report_at(DiagnosticKind::Structure, item);
    }
    Some(read.value)
}

/// `:94B::TRAD//EXCH/XFRA` or `:94B::TRAD//OTCO/AUSSERBOERSLICH`.
fn venue(item: &Item<'_, '_>, cx: &mut Context<'_>) -> Option<TradeVenue> {
    let venue = match item.value.split_once('/') {
        Some(("EXCH", mic)) if !mic.trim().is_empty() => Some(TradeVenue::Exchange(mic.trim().to_owned())),
        Some(("OTCO", name)) if !name.trim().is_empty() => Some(TradeVenue::OverTheCounter(name.trim().to_owned())),
        _ => None,
    };
    if venue.is_none() {
        cx.report_at(DiagnosticKind::UnknownCode, item);
    }
    venue
}

/// `:22F::PRIC//AVER` or `NET1`.
fn price_kind(item: &Item<'_, '_>, cx: &mut Context<'_>) -> DealPriceKind {
    match item.value.trim() {
        "AVER" => DealPriceKind::Average,
        "NET1" => DealPriceKind::Net,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            DealPriceKind::Other
        }
    }
}

/// `:22F::TTCO//`: with or without coupon, dividend, bonus or rights.
fn condition(item: &Item<'_, '_>, cx: &mut Context<'_>) -> TradeCondition {
    match item.value.trim() {
        "CBNS" => TradeCondition::CumBonus,
        "CCPN" => TradeCondition::CumCoupon,
        "CDIV" => TradeCondition::CumDividend,
        "CRTS" => TradeCondition::CumRights,
        "XBNS" => TradeCondition::ExBonus,
        "XCPN" => TradeCondition::ExCoupon,
        "XDIV" => TradeCondition::ExDividend,
        "XRTS" => TradeCondition::ExRights,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            TradeCondition::Other
        }
    }
}

/// One partial fill, a block `PAFILL` [Datenformate C.2 B1, C.3 B]; counts
/// as an entry. A fill without its quantity or deal price is reported and
/// left out.
pub(crate) fn partial_fill(block: &Block<'_>, cx: &mut Context<'_>) -> Result<Option<PartialFill>, ReadError> {
    cx.entry()?;
    let (mut quantity, mut price, mut price_kind, mut traded, mut venue) = (None, None, None, None, None);
    let (mut seen_quantity, mut seen_price) = (false, false);
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":36B:", "PAFI") => (seen_quantity, quantity) = (true, cx.quantity(&item)),
            (":90A:" | ":90B:", "DEAL") => {
                seen_price = true;
                price = deal_price(&item, cx);
                if price.is_none() {
                    cx.report_at(DiagnosticKind::InvalidAmount, &item);
                }
            }
            (":22F:", "PRIC") => price_kind = Some(self::price_kind(&item, cx)),
            (":98C:" | ":98A:", "TRAD") => traded = cx.timestamp(&item),
            (":94B:", "TRAD") => venue = self::venue(&item, cx),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    if !seen_quantity {
        cx.report(DiagnosticKind::MissingField, block.line, ":36B::PAFI");
    }
    if !seen_price {
        cx.report(DiagnosticKind::MissingField, block.line, ":90a::DEAL");
    }
    Ok(quantity.zip(price).map(|(quantity, price)| PartialFill { quantity, price, price_kind, traded, venue }))
}

/// Reports a confirmed `quantity` that is not the sum of the partial
/// `fills` ("Wenn Teilausführungen vorliegen, ist die Summe der
/// Teilausführungen in Folge B anzugeben" [Datenformate C.2]).
pub(crate) fn check_fills(quantity: Quantity, fills: &[PartialFill], field: &str, line: u32, cx: &mut Context<'_>) {
    if fills.is_empty() {
        return;
    }
    if sum(fills.iter().map(|fill| fill.quantity.value)) != Some(quantity.value) {
        cx.report(DiagnosticKind::Structure, line, field);
    }
}

/// The fields of sequence C both confirmations have, collected in any
/// order; the caller takes what only its message has.
#[derive(Debug, Default)]
pub(crate) struct TradeFields {
    traded: Slot<TradeDate>,
    price: Slot<PriceValue>,
    side: Slot<Side>,
    quantity: Slot<Quantity>,
    security: Option<SecurityId>,
    parties: Option<ConfirmationParties>,
    accrued_days: Option<i32>,
    venue: Option<TradeVenue>,
    price_kind: Option<DealPriceKind>,
    condition: Option<TradeCondition>,
    attributes: Option<InstrumentAttributes>,
    certificates: Vec<String>,
}

impl TradeFields {
    /// Takes `item` if it is a field of the trade; `quantity` is the
    /// qualifier of the confirmed quantity (`ADVI`, `CONF`).
    pub fn take(&mut self, item: &Item<'_, '_>, quantity: &str, cx: &mut Context<'_>) -> bool {
        match (item.tag, item.qualifier) {
            (":98A:" | ":98B:" | ":98C:", "TRAD") => self.traded = slot(item, trade_date(item)),
            (":90A:" | ":90B:", "DEAL") => self.price = slot(item, deal_price(item, cx)),
            (":99A:", "DAAC") => self.accrued_days = cx.number(item, days),
            (":94B:", "TRAD") => self.venue = venue(item, cx),
            (":22H:", "BUSE") => self.side = slot(item, side(item.value)),
            (":22F:", "PRIC") => self.price_kind = Some(price_kind(item, cx)),
            (":22F:", "TTCO") => self.condition = Some(condition(item, cx)),
            (":22H:", "PAYM") => {}
            (":36B:", qualifier) if qualifier == quantity => {
                self.quantity = slot(item, super::values::quantity(item.value).ok());
            }
            (":35B:", _) => self.security = Some(security(item, cx)),
            (":13B:", "CERT") => self.certificates.push(item.value.trim().to_owned()),
            _ => return false,
        }
        true
    }

    /// Takes the blocks within sequence C: `CONFPRTY` and `FIA`.
    pub fn take_blocks(&mut self, block: &Block<'_>, cx: &mut Context<'_>) -> Result<(), ReadError> {
        for inner in &block.blocks {
            match inner.name {
                "CONFPRTY" => self.parties = Some(parties(inner, cx)?),
                "FIA" => self.attributes = Some(attributes(inner, cx)),
                _ => cx.unknown_block(inner),
            }
        }
        Ok(())
    }

    /// The trade of `block`, once every field was taken: without the date,
    /// the deal price, the side, the confirmed quantity, the security or
    /// the parties it is [`ReadError::Malformed`], naming what is missing
    /// or cannot be read.
    pub fn finish(self, block: &Block<'_>, quantity: &str) -> Result<Trade, ReadError> {
        let line = block.line;
        Ok(Trade {
            traded: required(self.traded, ":98a::TRAD", line)?,
            price: required(self.price, ":90a::DEAL", line)?,
            side: required(self.side, ":22H::BUSE", line)?,
            quantity: required(self.quantity, &format!(":36B::{quantity}"), line)?,
            security: self.security.ok_or_else(|| malformed(":35B:", line))?,
            parties: self.parties.ok_or_else(|| malformed(":16R:CONFPRTY", line))?,
            accrued_days: self.accrued_days,
            venue: self.venue,
            price_kind: self.price_kind,
            condition: self.condition,
            attributes: self.attributes,
            certificates: self.certificates,
        })
    }
}

/// `:98A::TRAD//` (a day), `:98B::TRAD//VARI` (several days), `:98C::TRAD//`
/// (day and time).
fn trade_date(item: &Item<'_, '_>) -> Option<TradeDate> {
    match item.option()? {
        'B' => (item.value.trim() == "VARI").then_some(TradeDate::VariousDays),
        'A' | 'C' => timestamp(item.value).map(TradeDate::At),
        _ => None,
    }
}

/// `BUYI` or `SELL`.
pub(crate) fn side(value: &str) -> Option<Side> {
    match value.trim() {
        "BUYI" => Some(Side::Buy),
        "SELL" => Some(Side::Sell),
        _ => None,
    }
}
