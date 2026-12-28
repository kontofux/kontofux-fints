//! The consumer API contract of the convenience crate: `Bank` used exactly
//! as its README, ARCHITECTURE §16.1 ("The convenience crate") and GUIDE
//! ("In banking terms", "From plain fields") show it, against the testkit's
//! mock bank, with both facades.
//!
//! These tests protect the crate's promises: the facade owns its dialog
//! (`login`, calls, `logout`; nothing is sent without a login, nothing
//! while a challenge waits), challenges are the protocol library's values
//! and `resume` continues any of them, every operation is reachable through
//! `execute`, statements are paged, joined and read into the two-level model
//! in the format the bank offers and complete or an error, orders are
//! prepared from plain fields (with the library's character set policy) and
//! submitted as prepared, documents are acknowledged only after they were
//! handed over, and errors keep everything the bank and the readers said. Most tests are
//! generic over the facade and run once with each (`<test>::blocking`,
//! `<test>::client`).
//!
//! Nothing here talks to a real bank or touches a file outside
//! `tests/vectors`: the bank is the testkit's `MockBank`, the store its
//! `MemoryStore`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[macro_use]
mod support;

mod accounts;
mod amounts;
mod by_id;
mod charset;
mod debit;
mod dialog;
#[cfg(feature = "directory")]
mod directory;
mod errors;
mod exemption;
mod held;
mod held_orders;
mod incomplete;
mod internal;
mod interrupt;
mod kept;
mod listed;
mod login;
mod methods;
mod parity;
mod payee;
mod pending;
mod reach;
mod returned;
mod securities;
mod services;
mod setup;
mod summary;
mod transactions;
mod transfer;
mod trusted;
mod unattended;
