//! The codes of an MT 502 "(erweitert)" that the writer and the reader of
//! copies share [Datenformate C.1.2].

use crate::securities::{TradingSession, Validity};

/// `:22F::TRSE//`, how the price is determined.
pub(super) const SESSIONS: [(TradingSession, &str); 3] =
    [(TradingSession::Auction, "AUCT"), (TradingSession::Continuous, "CONT"), (TradingSession::DirectTrade, "DIHA")];

/// The standard codes of `:22F::TOOR/` for the kind of limit, the first
/// four without the sender code, the others with `ZEKR`.
pub(super) const ORDER_TYPES: [&str; 7] = ["MAKT", "LMTO", "STOP", "STLI", "MTLO", "OCOO", "TRST"];

/// The standard codes of `:22F::TOOR/` for a special condition.
pub(super) const SPECIAL_CONDITIONS: [&str; 4] = ["ALNO", "CARE", "ICEB", "XBST"];

/// `:22F::TILI//`, the standard time limits.
pub(super) const VALIDITIES: [(Validity, &str); 8] = [
    (Validity::Month, "GTMO"),
    (Validity::Day, "GDAY"),
    (Validity::UntilCancelled, "GTCA"),
    (Validity::ThroughDate, "GTHD"),
    (Validity::Opening, "OPEN"),
    (Validity::Closing, "CLOS"),
    (Validity::FillOrKill, "FIKI"),
    (Validity::ImmediateOrCancel, "IOCA"),
];

/// Whether `code` may be a bank's own code of a field whose standard codes
/// are `standard`: "ein institutsindividueller Code im Format a4, sofern
/// sich dieser nicht mit den oben genannten Codes abbilden lässt".
pub(super) fn is_bank_code<'c>(code: &str, mut standard: impl Iterator<Item = &'c str>) -> bool {
    code.len() == 4 && code.bytes().all(|byte| byte.is_ascii_uppercase()) && !standard.any(|known| known == code)
}
