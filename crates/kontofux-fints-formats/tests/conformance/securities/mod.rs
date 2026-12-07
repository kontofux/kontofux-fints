//! SWIFT MT 535 (statement of holdings) and MT 536 (statement of
//! transactions) as FinTS carries them for the securities business
//! ([Messages C.4.3.1] "Depotaufstellung", [Messages C.4.3.2]
//! "Depotumsätze": "Es ist das S.W.I.F.T.-Format MT 535 [MT 536] in der
//! Version „SRG 1998“ (s. [Datenformate]) einzustellen"), the order MT 502
//! "(erweitert)" and its confirmations MT 513 and MT 515 ([Messages
//! C.4.1.2.3]).
//!
//! [Datenformate] is FinTS 4.1 "Messages – Finanzdatenformate" of
//! 2014-01-20 (final version):
//! chapter C (general syntax of the SWIFT formats), C.1.2 (MT 502
//! "(erweitert)"), C.2 (MT 513), C.3 (MT 515), C.4 (MT 535) and C.5
//! (MT 536), cited as `[Datenformate C]`, `[Datenformate C.4]` etc.
//!
//! Vectors under `tests/vectors/mt5*/`, CR LF. The synthetic ones are part
//! of the repository and use the bank code 12345678 and invented
//! securities (`DE000TEST001`, WKN `TEST05`; the form of an ISIN is checked,
//! not its check digit):
//!
//! | File | Content |
//! |---|---|
//! | `mt535/statement.sta` | one message (`1/ONLY`): shares with a pending delivery and structured `:70E:`, a dollar bond with a blocked part, values and interest in two currencies, a fund by WKN; total value |
//! | `mt535/holdings.sta` | one statement over two messages (`1/MORE`, `2/LAST`), shares with blocked part and structured `:70C:`, a bond, a fund named by WKN only, values in two currencies |
//! | `mt535/empty.sta` | a depot without holdings (`:17B::ACTI//N`) |
//! | `mt536/sales.sta` | period and preparation without times (`:69A:`, `:98A:`), a sale of shares, a bond sold by WKN with accrued interest |
//! | `mt536/transactions.sta` | period with times (`:69B:`), purchase with narrative, a reversed delivery, a corporate action on a bond with intermediate balances |
//! | `mt536/empty.sta` | no transactions (`:17B::ACTI//N`) |
//! | `mt502/buy_market_wkn.sta`, `mt502/sell_stop_limit_bond.sta` | orders as the writer must produce them: a market purchase by WKN; a stop-limit sale of a bond in percent with special condition, date, cash account and depot key |
//! | `mt502/copy_subscription.sta` | a subscription as the copy the order status returns, with `:23G:NEWM/COPY` and `:70C::INCE//` |
//! | `mt513/buy.sta`, `mt513/partial_fills.sta` | a purchase without partial fills; a sale with three partial fills and the recap |
//! | `mt515/buy.sta`, `mt515/bond_sale.sta` | shares bought with their charges; a dollar bond sold, each amount converted in a block of its own |
//!
//! The examples of [Datenformate] are local-only (CONTRIBUTING.md,
//! "Local-only specification vectors"); their tests are skipped where a
//! file is absent:
//!
//! | File | Content |
//! |---|---|
//! | `mt535/spec_example.sta` | the "Beispiel" of [Datenformate C.4], fields as printed; the line of `:70E:` that the layout wraps after 35 characters is joined |
//! | `mt536/spec_example.sta` | the "Beispiel" of [Datenformate C.5], as printed, including its `:90B:` with `PRCT` |
//! | `mt502/spec_buy_market.sta`, `mt502/spec_sell_stop_limit.sta` | the first two "Beispiel"s of [Datenformate C.1.2] as the writer must produce them, with the leading CR LF the chapter's examples omit |
//! | `mt502/spec_copy_subscription.sta` | the third "Beispiel" of [Datenformate C.1.2] (a subscription) as the copy the order status returns, with `:23G:NEWM/COPY` |
//! | `mt513/spec_buy.sta`, `mt513/spec_partial_fills.sta` | the two "Beispiel"s of [Datenformate C.2], as printed |
//! | `mt515/spec_buy.sta`, `mt515/spec_bond.sta` | the two "Beispiel"s of [Datenformate C.3], as printed (the second with `:95Q:`) |
//!
//! The third example of [Datenformate C.1.2] (a subscription, `SUBS`) is
//! not a vector of the writer: `HKWPO` must carry `TRAD` [Messages
//! C.4.1.2.3], and the example contradicts its own table
//! (`:22F::TRTR//SUBS` without the sender code "„ZEKR“ (nur bei SUBS)").
//! As a copy it is read. The examples' ISINs have invalid check digits
//! (DE0123456789); they are kept as printed.
//!
//! The `:70C:` lines of the [Datenformate C.4] example do not follow the
//! structure the same chapter defines for that field (line numbers
//! missing or repeated); the tests therefore check the structure of
//! `:70C:` only with the synthetic vectors.

mod framing;
mod limits;
mod mt502;
mod mt502_copy;
mod mt513;
mod mt515;
mod mt535;
mod mt536;
mod robustness;
mod tolerance;

use kontofux_fints_formats::securities::{HoldingsStatement, Quantity, QuantityKind, Timestamp, TransactionStatement};
use kontofux_fints_formats::{
    Amount, Currency, Decimal, Limits, Read, ReadError, mt535 as reader535, mt536 as reader536,
};

use crate::support::{date, vector};

/// Reads an MT 535 document with default limits.
pub fn read535_bytes(document: &[u8]) -> Result<Read<Vec<HoldingsStatement>>, ReadError> {
    reader535::read(document, &Limits::default())
}

/// Reads an MT 536 document with default limits.
pub fn read536_bytes(document: &[u8]) -> Result<Read<Vec<TransactionStatement>>, ReadError> {
    reader536::read(document, &Limits::default())
}

/// Reads the MT 535 vector at `path`, which must be readable.
pub fn read535(path: &str) -> Read<Vec<HoldingsStatement>> {
    read535_bytes(&vector(path)).unwrap()
}

/// Reads the MT 536 vector at `path`, which must be readable.
pub fn read536(path: &str) -> Read<Vec<TransactionStatement>> {
    read536_bytes(&vector(path)).unwrap()
}

/// One message of the given lines, as [Datenformate C] frames it: a
/// leading CR LF, fields separated by CR LF, ended by CR LF `-`.
pub fn message(lines: &[&str]) -> Vec<u8> {
    format!("\r\n{}\r\n-", lines.join("\r\n")).into_bytes()
}

/// A decimal number as written in a test (`"52.7"`).
pub fn dec(text: &str) -> Decimal {
    Decimal::parse(text).unwrap()
}

/// An amount of money.
pub fn money(text: &str, currency: &str) -> Amount {
    Amount { value: dec(text), currency: Currency::new(currency).unwrap() }
}

/// A quantity in pieces.
pub fn units(text: &str) -> Quantity {
    Quantity::new(QuantityKind::Units, dec(text))
}

/// A quantity as face amount.
pub fn face(text: &str) -> Quantity {
    Quantity::new(QuantityKind::FaceAmount, dec(text))
}

/// A day without a time.
pub fn day(year: u16, month: u8, day_of_month: u8) -> Timestamp {
    Timestamp::new(date(year, month, day_of_month), None)
}

/// A day with a time of day.
pub fn at(year: u16, month: u8, day_of_month: u8, (hour, minute, second): (u8, u8, u8)) -> Timestamp {
    let time = kontofux_fints_formats::securities::TimeOfDay::new(hour, minute, second).unwrap();
    Timestamp::new(date(year, month, day_of_month), Some(time))
}
