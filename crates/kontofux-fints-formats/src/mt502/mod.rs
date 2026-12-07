//! SWIFT MT 502 "(erweitert)", order to buy or sell, SRG 2002, as FinTS
//! carries it for the securities order (`HKWPO` [Messages C.4.1.2.3]:
//! "Beim erstmaligen Senden der Wertpapierorder wird das S.W.I.F.T.-Format
//! MT 502 (erweitert) in der Version „SRG 2002“ … eingestellt"), written by
//! [`write()`], and as the bank returns a copy of it with the order status
//! and the order history, read by [`read()`].
//!
//! # What is written
//!
//! The rules are those of FinTS 4.1 "Messages – Finanzdatenformate"
//! (2014-01-20), chapter C.1.2 (cited as `[Datenformate C.1.2]`), with the
//! general syntax of chapter C and the rules `HKWPO` adds. One [`Order`]
//! becomes one message, in this order:
//!
//! | Sequence | Field | From |
//! |---|---|---|
//! | A `GENL` | `:20C::SEME//NONREF`, `:23G:NEWM` | constants; never `/COPY` ("In Feld A:23G darf nicht „/COPY“ gesendet werden") |
//! | | `:22F::TRTR//TRAD` | constant ("In Feld A:22F ist der Transaktionstyp „TRAD“ anzugeben") |
//! | B `ORDRDET` | `:94B::TRAD//EXCH/` MIC, `:94B::TRAD//OTCO[/name]`, `:94B::TRAD/ZEKR/FREE[/MIC]` | [`Order::venue`] |
//! | B1 `PRIC` | `:90A::LIMI//PRCT/`, `:90B::LIMI//ACTU/`, `STOP` likewise | the prices of [`Order::order_type`], one block each, positions 1 to 3 |
//! | | `:22H::BUSE//BUYI`, `SELL` | [`Order::side`] |
//! | | `:22F::TRSE//AUCT`, `CONT`, `DIHA` | [`Order::session`] |
//! | | `:22F::TOOR//` `MAKT`, `LMTO`, `STOP`, `STLI`; `:22F::TOOR/ZEKR/` `MTLO`, `OCOO`, `TRST`, a bank's code | [`Order::order_type`] |
//! | | `:22F::TOOR//` `ALNO`, `CARE`; `:22F::TOOR/ZEKR/` `ICEB`, `XBST`, a bank's code | [`Order::special`] |
//! | | `:22F::TILI//` `GTMO`, `GDAY`, `GTCA`, `GTHD`, `OPEN`, `CLOS`, `FIKI`, `IOCA`; `:22F::TILI/ZEKR/` a bank's code | [`Order::validity`] |
//! | | `:22H::PAYM//APMT` | constant |
//! | | `:98A::EXPI//` | the expiry of [`Order::validity`] |
//! | B2 `TRADPRTY` | `:95R::INVE/DEBL/` | the bank code of [`Order::depot`] |
//! | | `:97A::SAFE//`, `:97A::CASH//` bank code `/` number | [`Order::depot`], [`Order::cash_account`] |
//! | | `:70C::PACO//`, `:70C::SKDE//` | [`Order::contact`], [`Order::depot_key`] (a sale only) |
//! | | `:36B::ORDR//UNIT/`, `FAMT/` | [`Order::quantity`] |
//! | | `:36B::MAXF//` | the peak of [`SpecialCondition::Iceberg`] |
//! | | `:35B:ISIN ` ISIN, `:35B:/DE/` WKN | [`Order::instrument`] |
//!
//! The sender code `ZEKR` is written where the chapter asks for it: with
//! `FREE`, `MTLO`, `OCOO`, `TRST`, `ICEB`, `XBST` and every bank's own
//! code; nowhere else. The prices of `OCOO` and `TRST` follow "Belegung der
//! Preise in Subfolge B1 für OCOO und TRST": position 1 (`LIMI`) only where
//! given, then position 2 (`STOP`), then position 3 (`LIMI`).
//!
//! With the best-execution venue known, `FREE` is written together with
//! the exchange (`:94B::TRAD/ZEKR/FREE/XFRA`), as [Messages C.4 "Best
//! Execution"] asks for SRG 2002; [Datenformate C.1.2] (2014, older) says
//! the free text stays empty with `FREE`. [`Venue::BestExecution`] without
//! an exchange writes that older form.
//!
//! # Syntax
//!
//! A leading CR LF, the fields separated by CR LF, the message ended by
//! CR LF `-` [Datenformate C "Allgemeine Syntaxvereinbarungen"]. Numbers
//! (`d`) with a decimal comma, which is mandatory, and at least one digit
//! before it (`100,`, `52,7`), at most 15 characters with the comma. Text
//! (`x`) in the SWIFT character set: the printable characters of ISO 8859-1
//! but `{` and `}`; the document is ISO 8859-1. A line must not begin with
//! `:` or `-`.
//!
//! # What is refused
//!
//! Nothing is replaced or cut: the writer refuses, naming the field by its
//! tag and qualifier (`":70C::PACO"`):
//!
//! - [`WriteError::InvalidCharacter`]: a character outside the SWIFT set,
//!   or a text whose line would begin with `:` or `-`;
//! - [`WriteError::Length`]: a text longer than its field (`x ..30` for the
//!   name of an off-exchange system, `x ..35` for the accounts, the
//!   telephone number and the depot key, `x ..34` for the bank code), or
//!   empty;
//! - [`WriteError::Code`]: a MIC or a bank's own code that is not four
//!   upper-case letters or digits (a bank's code: letters, `a4`);
//! - [`WriteError::Amount`]: a quantity or a price that is zero or
//!   negative, or does not fit 15 characters with its comma;
//! - [`WriteError::Missing`]: `GTHD` without its date (`":98A::EXPI"`:
//!   "Feld muss belegt werden, wenn B:22F:TILI = „GTHD“"), a depot without
//!   a bank code (`":95R::INVE"`);
//! - [`WriteError::NotAllowed`]: a depot key on a purchase
//!   (`":70C::SKDE"`, "nur bei Verkäufen").
//!
//! A bank's own code that is one of the standard codes of its field is
//! refused as well ([`WriteError::Code`]): the chapter allows a bank's code
//! only "sofern sich dieser nicht mit den oben genannten Codes abbilden
//! lässt".
//!
//! # Copies
//!
//! The order status (`HIWSO`) and the order history return each order as
//! an MT 502 "(erweitert)" with `:23G:NEWM/COPY` ("Orderanzeigeinformation":
//! "A:23G: Es ist „/COPY“ anzugeben" [Messages C.4.2.2.3]). [`read()`]
//! reads them into [`OrderCopy`]s, with the same syntax, character set and
//! [`Limits`] as [`crate::mt535`]. A copy may have what an order may not:
//! ISIN and WKN with the description, `SUBS` with its incentive
//! (`:70C::INCE//`), a deal price (`DEAL`), the original quantity
//! (`:36B::ORDU//`).
//!
//! Tolerated and reported: a message without `/COPY` (`Structure`, read
//! as a copy); unknown fields, blocks and codes; a missing kind of limit
//! (`MissingField`); prices that do not fit the kind of limit, a second
//! kind of limit or special condition, and a peak `:36B::MAXF//` without
//! `ICEB` (`Structure`; the kind of limit is then absent, unless a deal
//! price stands in for the limit, "LIMI bzw. DEAL"); an iceberg without
//! its peak (`MissingField`, no special condition). Not tolerated
//! ([`ReadError::Malformed`]): a message without sequence A, B or B2, or
//! without `:22H::BUSE//`, `:97A::SAFE//`, `:36B::ORDR//` or `:35B:`.

mod codes;
mod copy;
mod write;

use crate::diag::{Limits, Read, ReadError, WriteError};
use crate::mt5xx;
pub use crate::mt940::Encoding;
use crate::securities::{Order, OrderCopy};
#[cfg(doc)]
use crate::securities::{SpecialCondition, Venue};

/// Writes `order` as an MT 502 "(erweitert)" message, ISO 8859-1, as
/// `HKWPO` carries it in its element "Wertpapierorder".
///
/// See the module documentation for what is written and refused.
///
/// # Errors
///
/// [`WriteError`] naming the field that cannot be written (see above).
pub fn write(order: &Order) -> Result<Vec<u8>, WriteError> {
    write::write(order)
}

/// Reads the copies of orders in an MT 502 document (`/COPY`, as the order
/// status and the order history return them): every message in it, as one
/// [`OrderCopy`] each.
///
/// `document` is untrusted input, bounded by `limits`; see the module
/// documentation, "Copies".
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<OrderCopy>>, ReadError> {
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
) -> Result<Read<Vec<OrderCopy>>, ReadError> {
    mt5xx::read(document, encoding, limits, copy::copy)
}
