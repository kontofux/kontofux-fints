//! The consumer API of key-file security (RAH-10): a key file used with an
//! access exactly as an application does, with both drivers, against the
//! testkit's mock bank speaking RAH-10 (docs/ARCHITECTURE.md §6.1; HBCI
//! B.3, B.6.2).
//!
//! Nothing here talks to a real bank or touches a file: key files are bytes
//! in memory, the keys are the synthetic ones of `tests/vectors/rah`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[macro_use]
mod support;

mod change;
mod dialogs;
mod file;
mod lock;
mod mixing;
mod rollover;
mod setup;
mod signature_ids;
mod tampering;
