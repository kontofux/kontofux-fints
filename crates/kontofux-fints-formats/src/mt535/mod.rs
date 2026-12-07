//! SWIFT MT 535, statement of holdings, as FinTS carries it for the
//! "Depotaufstellung" (`HIWPD` [Messages C.4.3.1]): the holdings of a
//! depot, valued where the bank values them.
//!
//! # What is read
//!
//! The rules are those of FinTS 4.1 "Messages – Finanzdatenformate"
//! (2014-01-20), chapter C.4, "MT 535, Version SRG 1998" (cited as
//! `[Datenformate C.4]`), with the general syntax of chapter C (field tags
//! separated by CR LF, a message ended by CR LF `-`, the SWIFT character
//! set with the upper half of ISO 8859-1). A document is a sequence of
//! messages; each becomes one [`HoldingsStatement`]. A statement the bank
//! splits over messages (`:28E:` `1/MORE`, …, `n/LAST`) is one statement
//! per message.
//!
//! | Sequence | Field | Goes to |
//! |---|---|---|
//! | A `GENL` | `:28E:` page and `ONLY`, `MORE`, `LAST` | [`HoldingsStatement::pagination`] |
//! | | `:13A::STAT//` | [`HoldingsStatement::number`] |
//! | | `:98a::PREP//`, `:98a::STAT//` (options A and C) | [`HoldingsStatement::prepared`], [`HoldingsStatement::as_of`] |
//! | | `:97A::SAFE//` bank code `/` depot number | [`HoldingsStatement::depot`] |
//! | | `:17B::ACTI//` `Y`, `N` | [`HoldingsStatement::has_holdings`] |
//! | | `:20C:`, `:23G:`, `:22F:` | constants, not kept |
//! | B `FIN` | `:35B:` | [`Position::security`] |
//! | | `:90A:` (`PRCT`), `:90B:` (`ACTU`), `:94B::PRIC//`, `:98a::PRIC//` | [`Position::price`] |
//! | | `:93B::AGGR//` | [`Position::total`] |
//! | | `:99A::DAAC//` | [`Position::accrued_days`] |
//! | | `:19A::HOLD//`, `:19A::ACRU//` | [`Position::market_values`], [`Position::accrued_interest`] |
//! | | `:92B::EXCH//` | [`Position::exchange_rate`] |
//! | | `:70E::HOLD//` (structured) | [`Position::details`] |
//! | B1 `SUBBAL` | `:93C:` qualifier, `UNIT`/`FAMT`, `AVAI`/`NAVL`, `N` | [`SubBalance`] |
//! | | `:94C::SAFE//` | [`SubBalance::safekeeping_country`] |
//! | | `:70C::SUBB//` (structured) | [`SubBalance::details`] |
//! | C `ADDINFO` | `:19A::HOLP//` | [`HoldingsStatement::total_value`] |
//!
//! Field `:35B:` holds `ISIN ` and the ISIN on its first line, a line
//! `/DE/` with the WKN, and the description in the lines left (four lines
//! in all) [Datenformate C.4]. The structured fields `:70E:` and `:70C:`
//! number their lines with a leading digit and separate their parts with
//! `+`; an empty part is an absent value. A line that does not begin with
//! the number 1 to 4, or whose number an earlier line of the field already
//! had, is not used, without a report: the chapter's own example has such
//! lines in `:70C:`.
//!
//! # Tolerance
//!
//! Tolerated and reported as [`Diagnostic`](crate::Diagnostic)s, with the
//! rest read as usual:
//!
//! - line ends other than CR LF (LF alone) and a missing `-` after the
//!   last message, as [`DiagnosticKind::Structure`]. A message that does
//!   not start with CR LF is read without a report: the examples of
//!   [Datenformate C.4] themselves begin with the first field;
//! - a field or a whole block (`:16R:` … `:16S:`) the reader does not
//!   know, as [`DiagnosticKind::UnknownField`]; its content is not used;
//! - a qualifier or code the reader does not know (`:93C:`, `:90a:`,
//!   `:94B:`), as [`DiagnosticKind::UnknownCode`], kept as `Other`;
//! - a missing `:28E:` or `:98a::STAT//`, as
//!   [`DiagnosticKind::MissingField`]; a date that is not a day, as
//!   [`DiagnosticKind::InvalidDate`]; the value is absent;
//! - a value or a quantity that is not a number, as
//!   [`DiagnosticKind::InvalidAmount`]: a market value or interest amount
//!   is absent, a sub-balance is dropped, a position whose `:93B:` cannot
//!   be read or is missing is dropped; a part of `:70E:` or `:70C:` that is
//!   not of its format is absent and reported (`InvalidDate`,
//!   `InvalidAmount`, `UnknownCode`);
//! - a price in option B with the percent code `PRCT` (as the examples of
//!   [Datenformate C.5] write it), read as a percentage and reported as
//!   `Structure`;
//! - contradictions the reader can see, as `Structure`, with the values as
//!   written: `:17B:` `N` with positions or `Y` without; a `:93B::AGGR//`
//!   that is not the sum of its sub-balances; a `:19A::HOLP//` that is not
//!   the sum of the positions' `:19A:` values in its currency; a missing
//!   `:17B:` is `MissingField`, and the statement then has holdings if it
//!   has positions;
//! - characters outside the character set of [Datenformate C] (the SWIFT
//!   set and the upper half of ISO 8859-1; "das empfangende System sollte
//!   … keine Aufträge ablehnen"), as [`DiagnosticKind::Charset`].
//!
//! Not tolerated ([`ReadError::Malformed`], naming the field or block): a
//! message without sequence A (`:16R:GENL`), without `:97A:`, a block that
//! is not closed before the message ends (`:16S:` with the name of another
//! block, or none at all), and a position (`:16R:FIN`) without `:35B:`. A document whose first field is not an MT field is
//! [`ReadError::NotRecognised`]; an empty one has no statements.
//!
//! # Bounds
//!
//! [`Limits`]: the document's length (`max_len`, before anything is
//! decoded), messages (`max_statements`), positions of the whole document
//! (`max_entries`), the length of one field (`max_text_len`), the nesting
//! of blocks (`max_depth`) and the diagnostics kept (`max_diagnostics`). The reader is a pure function of
//! its input, linear in its length, and does not panic.
//!
//! # Character set
//!
//! As for MT940 ([`crate::mt940`]): UTF-8 if the document is valid UTF-8,
//! ISO 8859-1 otherwise (FinTS sends ISO 8859-1); [`read_with_encoding`]
//! overrides the guess.

mod details;
mod position;

use crate::diag::{DiagnosticKind, Limits, Read, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::general::{Statement, general};
use crate::mt5xx::values::{signed_money, sum};
use crate::mt5xx::{self, Context, Item};
pub use crate::mt940::Encoding;
#[cfg(doc)]
use crate::securities::SubBalance;
use crate::securities::{HoldingsStatement, Position};
use crate::types::Amount;

/// Reads an MT 535 document: every message in it, as one
/// [`HoldingsStatement`] each.
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<HoldingsStatement>>, ReadError> {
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
) -> Result<Read<Vec<HoldingsStatement>>, ReadError> {
    mt5xx::read(document, encoding, limits, statement)
}

/// One message.
fn statement(message: &Block<'_>, cx: &mut Context<'_>) -> Result<HoldingsStatement, ReadError> {
    let general = general(message, Statement::Holdings, cx)?;
    let (mut positions, mut sequences_b) = (Vec::new(), 0usize);
    let mut total_value = None;
    let mut seen_general = false;
    for block in &message.blocks {
        match block.name {
            "GENL" if !seen_general => seen_general = true,
            "FIN" => {
                cx.entry()?;
                sequences_b = sequences_b.saturating_add(1);
                positions.extend(position::position(block, cx)?);
            }
            "ADDINFO" => total_value = additional_information(block, cx),
            _ => cx.unknown_block(block),
        }
    }
    let has_holdings = general.activity(sequences_b > 0, cx);
    if let Some((total, line)) = total_value {
        check_total(total, &positions, line, cx);
    }
    Ok(HoldingsStatement {
        pagination: general.pagination,
        number: general.number,
        prepared: general.prepared,
        as_of: general.as_of,
        depot: general.depot,
        has_holdings,
        positions,
        unreadable: cx.take_unreadable(),
        total_value: total_value.map(|(total, _)| total),
    })
}

/// Sequence C `ADDINFO`: the value of all holdings, `:19A::HOLP//`.
fn additional_information(block: &Block<'_>, cx: &mut Context<'_>) -> Option<(Amount, u32)> {
    let mut total = None;
    for field in &block.fields {
        let item = Item::of(field);
        match (item.tag, item.qualifier) {
            (":19A:", "HOLP") => total = cx.number(&item, signed_money).map(|money| (money, item.line)),
            _ => cx.unknown(&item),
        }
    }
    for inner in &block.blocks {
        cx.unknown_block(inner);
    }
    total
}

/// Reports a total that is not the "Summe der Beträge aus B:19A: (d.h.
/// sowohl Kurswerte als auch Stückzinsen)" in its currency.
fn check_total(total: Amount, positions: &[Position], line: u32, cx: &mut Context<'_>) {
    let values = positions
        .iter()
        .flat_map(|position| position.market_values.iter().chain(&position.accrued_interest))
        .filter(|value| value.currency == total.currency)
        .map(|value| value.value);
    if sum(values) != Some(total.value) {
        cx.report(DiagnosticKind::Structure, line, ":19A::HOLP");
    }
}
