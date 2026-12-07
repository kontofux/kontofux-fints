//! SWIFT MT 515, client confirmation of purchase or sale
//! ("Wertpapierabrechnung"), SRG 1998, as FinTS carries it in `HIWPO`,
//! `HIWSO` and the order history [Messages C.4.1.2.3
//! "Wertpapierabrechnung": "im Format MT 515 in Version „SRG 1998“ (s.
//! \[Datenformate\])"].
//!
//! # What is read
//!
//! The rules are those of FinTS 4.1 "Messages – Finanzdatenformate"
//! (2014-01-20), chapter C.3 (cited as `[Datenformate C.3]`), with the
//! general syntax of chapter C, as for [`crate::mt535`]. Each message
//! becomes one [`Settlement`]. Sequences A, B (`PAFILL`) and C (`CONFDET`,
//! with C1 `CONFPRTY` and C2 `FIA`) are read as for [`crate::mt513`], with
//! `:36B::CONF//` for the quantity; besides:
//!
//! | Sequence | Field | Goes to |
//! |---|---|---|
//! | C `CONFDET` | `:98C::SETT//` | [`Settlement::settled`] |
//! | | `:19A::SETT//` (`N` negative) | [`Settlement::total`] |
//! | D `SETDET` | `:22F::SETR//TRAD`, `:17B::STAN//N` | constants, not kept |
//! | D3 `AMT` | `:19A:` with its qualifier (`N` negative) | [`SettlementAmounts::amounts`] |
//! | | `:98A::VALU//`, `:92B::EXCH//` | [`SettlementAmounts::value_date`], [`SettlementAmounts::exchange_rate`] |
//!
//! # Tolerance
//!
//! As [`crate::mt513`]; besides, reported as `Structure` and read: the
//! executing bank as `:95Q::INVE//` instead of `:95R::INVE/DEBL/`, as the
//! second example of [Datenformate C.3] writes it. An amount of sequence
//! D3 that cannot be read is left out and reported (`InvalidAmount`); one
//! with a qualifier the reader has no name for is kept as `Other` and
//! reported (`UnknownCode`).
//!
//! Not tolerated ([`ReadError::Malformed`]): what [`crate::mt513`] does not
//! tolerate, with `:36B::CONF//` for `:36B::ADVI//`, and a sequence C
//! without `:98C::SETT//` or `:19A::SETT//`.
//!
//! # Bounds
//!
//! [`Limits`]: as for [`crate::mt535`]; partial fills and amounts count
//! as entries.

use crate::diag::{DiagnosticKind, Limits, Read, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::trade::{Slot, TradeFields, check_fills, general, partial_fill, required, slot};
use crate::mt5xx::values::{date, exchange_rate, signed_money, timestamp};
use crate::mt5xx::{self, Context, Item, malformed};
pub use crate::mt940::Encoding;
use crate::securities::{AmountKind, Settlement, SettlementAmounts, Timestamp, Trade};
use crate::types::Amount;

/// Reads an MT 515 document: every message in it, as one [`Settlement`]
/// each.
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<Settlement>>, ReadError> {
    read_with_encoding(document, Encoding::Guess, limits)
}

/// Like [`read`], for a document whose encoding is known.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read_with_encoding(
    document: &[u8],
    encoding: Encoding,
    limits: &Limits,
) -> Result<Read<Vec<Settlement>>, ReadError> {
    mt5xx::read(document, encoding, limits, settlement)
}

/// One message.
fn settlement(message: &Block<'_>, cx: &mut Context<'_>) -> Result<Settlement, ReadError> {
    let prepared = general(message, cx)?;
    let (mut fills, mut details, mut amounts) = (Vec::new(), None, None);
    let mut seen_general = false;
    for block in &message.blocks {
        match block.name {
            "GENL" if !seen_general => seen_general = true,
            "PAFILL" => fills.extend(partial_fill(block, cx)?),
            "CONFDET" if details.is_none() => details = Some((confirmation_details(block, cx)?, block.line)),
            "SETDET" if amounts.is_none() => amounts = Some(settlement_details(block, cx)?),
            _ => cx.unknown_block(block),
        }
    }
    let ((trade, settled, total), line) = details.ok_or_else(|| malformed(":16R:CONFDET", message.line))?;
    check_fills(trade.quantity, &fills, ":36B::CONF", line, cx);
    Ok(Settlement { prepared, fills, trade, settled, total, amounts: amounts.unwrap_or_default() })
}

/// Sequence C `CONFDET`: the trade, when it was settled and the
/// settlement amount.
fn confirmation_details(block: &Block<'_>, cx: &mut Context<'_>) -> Result<(Trade, Timestamp, Amount), ReadError> {
    let mut fields = TradeFields::default();
    let (mut settled, mut total): (Slot<Timestamp>, Slot<Amount>) = (None, None);
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":98C:" | ":98A:", "SETT") => settled = slot(&item, timestamp(item.value)),
            (":19A:", "SETT") => total = slot(&item, signed_money(item.value)),
            _ if fields.take(&item, "CONF", cx) => {}
            _ => cx.unknown(&item),
        }
    }
    fields.take_blocks(block, cx)?;
    let trade = fields.finish(block, "CONF")?;
    let settled = required(settled, ":98C::SETT", block.line)?;
    let total = required(total, ":19A::SETT", block.line)?;
    Ok((trade, settled, total))
}

/// Sequence D `SETDET`: its constants and the blocks of amounts D3 `AMT`.
fn settlement_details(block: &Block<'_>, cx: &mut Context<'_>) -> Result<Vec<SettlementAmounts>, ReadError> {
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":22F:", "SETR") | (":17B:", "STAN") => {}
            _ => cx.unknown(&item),
        }
    }
    let mut blocks = Vec::new();
    for inner in &block.blocks {
        match inner.name {
            "AMT" => blocks.push(amounts(inner, cx)?),
            _ => cx.unknown_block(inner),
        }
    }
    Ok(blocks)
}

/// One block D3 `AMT`; each amount counts as an entry.
fn amounts(block: &Block<'_>, cx: &mut Context<'_>) -> Result<SettlementAmounts, ReadError> {
    let mut amounts = SettlementAmounts::default();
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":19A:", qualifier) => {
                cx.entry()?;
                if let Some(money) = cx.number(&item, signed_money) {
                    amounts.amounts.push((amount_kind(qualifier, &item, cx), money));
                }
            }
            (":98A:", "VALU") => {
                amounts.value_date = date(item.value);
                if amounts.value_date.is_none() {
                    cx.report_at(DiagnosticKind::InvalidDate, &item);
                }
            }
            (":92B:", "EXCH") => amounts.exchange_rate = cx.number(&item, exchange_rate),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    Ok(amounts)
}

/// The qualifier of an amount of sequence D3.
fn amount_kind(qualifier: &str, item: &Item<'_, '_>, cx: &mut Context<'_>) -> AmountKind {
    match qualifier {
        "ACRU" => AmountKind::AccruedInterest,
        "EXEC" => AmountKind::ExecutingBroker,
        "CHAR" => AmountKind::Charges,
        "LOCO" => AmountKind::LocalBroker,
        "COUN" => AmountKind::CountryTax,
        "DEAL" => AmountKind::Deal,
        "ISDI" => AmountKind::Discount,
        "LEVY" => AmountKind::Levy,
        "LOCL" => AmountKind::LocalTax,
        "MACO" => AmountKind::Clearing,
        "MARG" => AmountKind::Margin,
        "ORGV" => AmountKind::OriginalFace,
        "POST" => AmountKind::Postage,
        "REGF" => AmountKind::XetraFee,
        "SHIP" => AmountKind::Shipping,
        "SPCN" => AmountKind::Commission,
        "STAM" => AmountKind::Stamp,
        "STEX" => AmountKind::ExchangeTax,
        "TRAN" => AmountKind::TransferTax,
        "TRAX" => AmountKind::TransactionTax,
        "VATA" => AmountKind::Vat,
        "WITH" => AmountKind::Withholding,
        "OTHR" => AmountKind::OtherCharges,
        "RESU" => AmountKind::Converted,
        "OCMT" => AmountKind::SettlementConverted,
        _ => {
            cx.report_at(DiagnosticKind::UnknownCode, item);
            AmountKind::Other
        }
    }
}
