//! SWIFT MT 536, statement of transactions, as FinTS carries it for the
//! "Depotumsätze" (`HIWDU` [Messages C.4.3.2]): what came into and went
//! out of a depot in a period.
//!
//! # What is read
//!
//! The rules are those of FinTS 4.1 "Messages – Finanzdatenformate"
//! (2014-01-20), chapter C.5, "MT 536, Version SRG 1998" (cited as
//! `[Datenformate C.5]`), with the general syntax of chapter C, as for
//! [`crate::mt535`]. Each message becomes one [`TransactionStatement`].
//!
//! | Sequence | Field | Goes to |
//! |---|---|---|
//! | A `GENL` | `:28E:`, `:13A::STAT//`, `:98a::PREP//` | [`TransactionStatement::pagination`], [`TransactionStatement::number`], [`TransactionStatement::prepared`] |
//! | | `:69A::STAT//` from `/` to (dates), `:69B::STAT//` (dates and times) | [`TransactionStatement::period`] |
//! | | `:97A::SAFE//` | [`TransactionStatement::depot`] |
//! | | `:17B::ACTI//` | [`TransactionStatement::has_transactions`] |
//! | B `FIN` | `:35B:`, `:90a:`, `:94B:`, `:98a::PRIC//` | [`SecurityMovements::security`], [`SecurityMovements::price`] |
//! | | `:93B:` `FIOP`, `INOP`, `FICL`, `INCL` | [`SecurityMovements::balances`] |
//! | B1 `TRAN`, B1a `LINK` | `:20C::RELA//NONREF` | constant, not kept |
//! | B1b `TRANSDET` | `:36B::PSTA//` | [`SecurityTransaction::quantity`] |
//! | | `:99A::DAAC//` | [`SecurityTransaction::accrued_days`] |
//! | | `:19A::PSTA//`, `:19A::ACRU//` (sign `N`) | [`SecurityTransaction::amount`], [`SecurityTransaction::accrued_interest`] |
//! | | `:22F::TRAN//` `BOLE`, `COLL`, `CORP`, `SETT` | [`SecurityTransaction::indicator`] |
//! | | `:22H::REDE//` `RECE`, `DELI`; `:22H::PAYM//FREE` | [`SecurityTransaction::direction`]; constant |
//! | | `:98a::ESET//`, `:98a::SETT//` | [`SecurityTransaction::trade_date`], [`SecurityTransaction::settlement_date`] |
//! | | `:25D::MOVE//REVE` | [`SecurityTransaction::is_reversal`] |
//! | | `:70E::TRDE//` (free text, up to ten lines) | [`SecurityTransaction::narrative`] |
//!
//! # Tolerance
//!
//! As for MT 535 ([`crate::mt535`], "Tolerance"), and in addition:
//!
//! - `:23G:` is accepted as `:23G:NEWM` and as `:23G::NEWM`: the table of
//!   [Datenformate C.5] spells the second, its example the first; neither
//!   is reported;
//! - a sequence B1 without its details B1b is not kept and reported as
//!   [`DiagnosticKind::MissingField`];
//! - a transaction without `:22H::REDE//` or with an unknown direction is
//!   dropped and reported (`MissingField`, `UnknownCode`): its meaning
//!   would be guessed; so is one without a quantity `:36B::PSTA//` that can
//!   be read;
//! - a transaction without `:22F::TRAN//` is kept with the indicator
//!   `Other` and reported (`MissingField`); one without `:98a::ESET//`
//!   has no trade date and is reported;
//! - a balance `:93B:` of another qualifier than `FIOP`, `INOP`, `FICL`,
//!   `INCL`, or that cannot be read, is left out and reported;
//! - a missing or unreadable `:69a:` is reported, and the period is
//!   absent.
//!
//! Not tolerated ([`ReadError::Malformed`]): a message without sequence A
//! or `:97A:`, a block not closed before the message ends, a sequence B
//! without `:35B:`. Bounds as for MT 535; every transaction (B1b) counts
//! against `max_entries`.

mod transaction;

use crate::diag::{Limits, Read, ReadError};
use crate::mt5xx::block::Block;
use crate::mt5xx::general::{Statement, general};
use crate::mt5xx::{self, Context};
pub use crate::mt940::Encoding;
use crate::securities::TransactionStatement;
#[cfg(doc)]
use crate::{
    diag::DiagnosticKind,
    securities::{SecurityMovements, SecurityTransaction},
};

/// Reads an MT 536 document: every message in it, as one
/// [`TransactionStatement`] each.
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<TransactionStatement>>, ReadError> {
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
) -> Result<Read<Vec<TransactionStatement>>, ReadError> {
    mt5xx::read(document, encoding, limits, statement)
}

/// One message.
fn statement(message: &Block<'_>, cx: &mut Context<'_>) -> Result<TransactionStatement, ReadError> {
    let general = general(message, Statement::Transactions, cx)?;
    let mut securities = Vec::new();
    let mut seen_general = false;
    for block in &message.blocks {
        match block.name {
            "GENL" if !seen_general => seen_general = true,
            "FIN" => securities.push(transaction::movements(block, cx)?),
            _ => cx.unknown_block(block),
        }
    }
    let has_transactions = general.activity(!securities.is_empty(), cx);
    Ok(TransactionStatement {
        pagination: general.pagination,
        number: general.number,
        prepared: general.prepared,
        period: general.period,
        depot: general.depot,
        has_transactions,
        securities,
        unreadable: cx.take_unreadable(),
    })
}
