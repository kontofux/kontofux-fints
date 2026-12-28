//! The consumer API contract: the public API used exactly as
//! `docs/GUIDE.md` and `docs/ARCHITECTURE.md` §18 show it, against the
//! testkit's mock bank, with both drivers.
//!
//! These tests protect the concept's promises: challenges are values
//! (§10), state and store are persisted at the right moments and survive a
//! restart (§11), both drivers behave alike and keep the session rules
//! (§12), and every failure is a typed error that keeps the bank's return
//! codes (§15.2). Most tests are generic over the driver and run once with
//! each (`<test>::blocking`, `<test>::client`); `guide` follows the
//! documented flows literally with the driver each one shows.
//!
//! Nothing here talks to a real bank or touches a file: the bank is the
//! testkit's `MockBank`, the store its `MemoryStore`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[macro_use]
mod support;

mod answers;
mod banks;
mod cancel;
mod challenges;
mod credentials;
mod debit;
mod debit_period;
mod dialogs;
mod doubt;
mod drivers;
mod errors;
mod exemption;
mod fates;
mod guide;
mod held;
mod internal;
mod interrupt;
mod login;
mod parity;
mod payee;
mod payee_shapes;
mod pending;
mod read;
mod restart;
mod returned;
mod scheduled;
mod securities;
mod services;
mod setup;
mod standing;
mod store;
mod tolerance;
mod trace;
mod transfer;
mod trusted;
mod unattended;
mod versions;
