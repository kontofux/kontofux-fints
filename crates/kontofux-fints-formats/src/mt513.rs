//! SWIFT MT 513, client advice of execution ("Ausführungsanzeige"), SRG
//! 1998, as FinTS carries it in `HIWPO`, `HIWSO` and the order history
//! [Messages C.4.1.2.3 "Ausführungsanzeige": "im Format MT 513 in Version
//! „SRG 1998“ (s. \[Datenformate\])"].
//!
//! # What is read
//!
//! The rules are those of FinTS 4.1 "Messages – Finanzdatenformate"
//! (2014-01-20), chapter C.2 (cited as `[Datenformate C.2]`), with the
//! general syntax of chapter C, as for [`crate::mt535`]. Each message
//! becomes one [`ExecutionNotice`].
//!
//! | Sequence | Field | Goes to |
//! |---|---|---|
//! | A `GENL` | `:98C::PREP//` | [`ExecutionNotice::prepared`] |
//! | | `:20C:`, `:23G:`, `:22F::TRTR//`, A1 `LINK` | constants, not kept |
//! | B `RCAP`, B1 `PAFILL` | `:36B::PAFI//`, `:90a::DEAL//`, `:22F::PRIC//`, `:98C::TRAD//`, `:94B::TRAD//` | [`ExecutionNotice::partial_fills`] |
//! | B `RCAP` | `:36B::ORDR//`, `:36B::PREX//`, `:36B::REMA//` | [`ExecutionNotice::recap`] |
//! | C `ORDRDET` | `:98a::TRAD//` (A, B `VARI`, C) | [`Trade::traded`] |
//! | | `:90a::DEAL//`, `:99A::DAAC//`, `:94B::TRAD//` | [`Trade::price`], [`Trade::accrued_days`], [`Trade::venue`] |
//! | | `:22H::BUSE//`, `:22F::PRIC//`, `:22F::TTCO//` | [`Trade::side`], [`Trade::price_kind`], [`Trade::condition`] |
//! | C1 `CONFPRTY` | `:95R::INVE/DEBL/`, `:97A::SAFE//`, `:97A::CASH//`, `:70E::DECL//` | [`Trade::parties`] |
//! | C | `:36B::ADVI//`, `:35B:` | [`Trade::quantity`], [`Trade::security`] |
//! | C2 `FIA` | `:22F:` (`MICO`, `FORM`, `PFRE`, `PREF`, `PAYS`, `REST`), `:11A::DENO//`, `:98A:`, `:92A:`, `:13B:`, `:70E::FIAN//` | [`Trade::attributes`] |
//! | C | `:13B::CERT//` | [`Trade::certificates`] |
//!
//! # Tolerance
//!
//! As [`crate::mt535`] (line ends, unknown fields, blocks and codes,
//! character set), and reported as `Structure`, with the values as
//! written: a quantity of `:36B::ADVI//` that is not the sum of the partial
//! fills ("Wenn Teilausführungen vorliegen, ist die Summe der
//! Teilausführungen in Folge B anzugeben"); a recap whose ordered quantity
//! is not what was executed before, now and what remains.
//!
//! A partial fill without its quantity or deal price, and a recap without
//! one of its three quantities, are left out and reported
//! (`MissingField`, or as the value that cannot be read).
//!
//! Not tolerated ([`ReadError::Malformed`], naming the field or block): a
//! message without sequence A or C, or a sequence C without `:98a::TRAD//`,
//! `:90a::DEAL//`, `:22H::BUSE//`, `:36B::ADVI//`, `:35B:` or the parties
//! C1 with the executing bank (`:95R::INVE/DEBL/`), or with one of them
//! that cannot be read.
//!
//! # Bounds
//!
//! [`Limits`]: as for [`crate::mt535`]; partial fills count as entries.

use crate::diag::{DiagnosticKind, Limits, Read, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::trade::{TradeFields, check_fills, general, partial_fill};
use crate::mt5xx::values::sum;
use crate::mt5xx::{self, Context, Item, malformed};
pub use crate::mt940::Encoding;
use crate::securities::{ExecutionNotice, OrderRecap, PartialFill, Quantity, Trade};

/// Reads an MT 513 document: every message in it, as one
/// [`ExecutionNotice`] each.
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<ExecutionNotice>>, ReadError> {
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
) -> Result<Read<Vec<ExecutionNotice>>, ReadError> {
    mt5xx::read(document, encoding, limits, notice)
}

/// One message.
fn notice(message: &Block<'_>, cx: &mut Context<'_>) -> Result<ExecutionNotice, ReadError> {
    let prepared = general(message, cx)?;
    let (mut fills, mut recap, mut trade) = (Vec::new(), None, None);
    let mut seen_general = false;
    for block in &message.blocks {
        match block.name {
            "GENL" if !seen_general => seen_general = true,
            "RCAP" if recap.is_none() => recap = Some(recapitulation(block, &mut fills, cx)?),
            "ORDRDET" if trade.is_none() => trade = Some((order_details(block, cx)?, block.line)),
            _ => cx.unknown_block(block),
        }
    }
    let (trade, line) = trade.ok_or_else(|| malformed(":16R:ORDRDET", message.line))?;
    check_fills(trade.quantity, &fills, ":36B::ADVI", line, cx);
    let recap = recap.flatten();
    if let Some((recap, line)) = recap {
        check_recap(&recap, &fills, line, cx);
    }
    Ok(ExecutionNotice { prepared, fills, recap: recap.map(|(recap, _)| recap), trade })
}

/// Sequence B `RCAP`: the partial fills B1 and the quantities ordered,
/// executed before and remaining, with the line of the block; the recap
/// is `None` (reported) without one of them.
fn recapitulation(
    block: &Block<'_>,
    fills: &mut Vec<PartialFill>,
    cx: &mut Context<'_>,
) -> Result<Option<(OrderRecap, u32)>, ReadError> {
    for inner in &block.blocks {
        match inner.name {
            "PAFILL" => fills.extend(partial_fill(inner, cx)?),
            _ => cx.unknown_block(inner),
        }
    }
    let mut quantities: [Option<Option<Quantity>>; 3] = [None; 3];
    for field in &block.fields {
        let item = Item::of(field);
        let index = match (item.tag, item.qualifier) {
            (":36B:", "ORDR") => 0,
            (":36B:", "PREX") => 1,
            (":36B:", "REMA") => 2,
            _ => {
                cx.unknown(&item);
                continue;
            }
        };
        if let Some(slot) = quantities.get_mut(index) {
            *slot = Some(cx.quantity(&item));
        }
    }
    for (quantity, field) in quantities.iter().zip([":36B::ORDR", ":36B::PREX", ":36B::REMA"]) {
        if quantity.is_none() {
            cx.report(DiagnosticKind::MissingField, block.line, field);
        }
    }
    let [ordered, previously_executed, remaining] = quantities.map(Option::flatten);
    Ok(ordered.zip(previously_executed).zip(remaining).map(|((ordered, previously_executed), remaining)| {
        (OrderRecap { ordered, previously_executed, remaining }, block.line)
    }))
}

/// Reports a recap whose ordered quantity is not what was executed
/// before, in the fills of this notice and what remains (300 = 120 + 80 +
/// 100 in the example of [Datenformate C.2]).
fn check_recap(recap: &OrderRecap, fills: &[PartialFill], line: u32, cx: &mut Context<'_>) {
    let parts = [recap.previously_executed.value, recap.remaining.value]
        .into_iter()
        .chain(fills.iter().map(|fill| fill.quantity.value));
    if sum(parts) != Some(recap.ordered.value) {
        cx.report(DiagnosticKind::Structure, line, ":36B::ORDR");
    }
}

/// Sequence C `ORDRDET`.
fn order_details(block: &Block<'_>, cx: &mut Context<'_>) -> Result<Trade, ReadError> {
    let mut fields = TradeFields::default();
    for field in &block.fields {
        let item = Item::of(field);
        if !fields.take(&item, "ADVI", cx) {
            cx.unknown(&item);
        }
    }
    fields.take_blocks(block, cx)?;
    fields.finish(block, "ADVI")
}
