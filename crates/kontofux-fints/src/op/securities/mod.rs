//! The securities business [Messages C.4]: what a depot holds
//! ([`DepotStatement`], MT 535), what moved in it ([`DepotTransactions`],
//! MT 536), securities orders ([`SecuritiesOrder`], MT 502) and what
//! follows them: their states ([`SecuritiesOrders`]), changes
//! ([`ChangeSecuritiesOrder`]) and cancellations ([`CancelSecuritiesOrder`]).
//!
//! | Operation | Segment | Output |
//! |---|---|---|
//! | [`DepotStatement`] | `HKWPD` 6 | one [`DepotStatementPage`] per page: an MT 535 fragment |
//! | [`DepotTransactions`] | `HKWDU` 5 | one [`DepotTransactionsPage`] per page: an MT 536 fragment |
//! | [`SecuritiesOrder`] | `HKWPO` 5 | [`SecuritiesOrderReceipt`] |
//! | [`SecuritiesOrders`] | `HKWSO` 5 | the [`SecuritiesOrderState`]s of one page |
//! | [`ChangeSecuritiesOrder`] | `HKWOA` 4 | [`SecuritiesOrderReceipt`] |
//! | [`CancelSecuritiesOrder`] | `HKWPS` 3 | [`SecuritiesOrderReceipt`] |
//!
//! The library carries the SWIFT messages and does not read them:
//! `kontofux-fints-formats` reads MT 535, MT 536, MT 513 and MT 515 and
//! writes the MT 502 of an order from typed values.
//!
//! # Depots
//!
//! A depot is not a SEPA account: it is in the user parameter data only,
//! named by its national number ([`crate::state::UserParameters::accounts`],
//! the accounts that permit `HKWPD`), and every segment of the chapter names
//! it as `ktv`.
//!
//! # Orders and important information
//!
//! The order transactions are orders: strong customer authentication, a
//! journal record before sending, "may or may not have been executed" on a
//! lost answer ([`crate::dialog::OrderIntent`]). A bank may hold an order
//! back until the customer has read and confirmed its current "wichtige
//! Informationen" or an appropriateness warning (return code 3060,
//! "Erneutes Senden erforderlich", new
//! [`SecuritiesOrderReceipt::important_information`]; all three make
//! [`SecuritiesOrderReceipt::confirmation_required`] true): the application
//! shows them, the user confirms, and the application submits the order
//! again with [`SecuritiesOrder::confirming`] and
//! [`SecuritiesOrder::acknowledging`] [Messages C.4 "Angemessenheit",
//! C.4.1.2.3]. The library never confirms on the user's behalf: the
//! confirmation is a new order with its own authorisation and journal
//! record, not a step of the engine (docs/ARCHITECTURE.md §19.1).
//!
//! The specification does not say whether a bank answers with 3060 before
//! or after the TAN. The bank's securities processor checks an order it
//! receives, which is once it is authorised: the golden exchanges and the
//! mock bank answer 3060 with the TAN. A bank that answers it to the first
//! submission, without a challenge, gives the same receipt.

mod cancel;
mod change;
mod convert;
mod depot;
mod order;
mod receipt;
mod status;
mod turnovers;

pub use self::cancel::CancelSecuritiesOrder;
pub use self::change::ChangeSecuritiesOrder;
pub use self::depot::{DepotStatement, DepotStatementPage};
pub use self::order::SecuritiesOrder;
pub use self::receipt::{
    ImportantInformation, InformationRef, SecuritiesOrderReceipt, SecuritiesOrderRef, TargetMarketCriterion,
};
pub use self::status::{SecuritiesOrderState, SecuritiesOrders};
pub use self::turnovers::{DepotTransactions, DepotTransactionsPage, SecurityRef};
pub use crate::v3::segment::business::securities::{
    InformationKind, OrderStatus as SecuritiesOrderStatus, PriceQuality, ReferenceKind,
};
