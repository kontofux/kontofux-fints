//! The transport's contract, against a TLS server on 127.0.0.1 in the test
//! process: the request a bank receives, the answers it may give, every
//! failure with its `Kind` and `Delivery`, the certificate check and what
//! `Debug` may show (crate documentation; ARCHITECTURE §12.1, §15.4;
//! [Formals I.4.1.1], [PINTAN A], RESEARCH R 12).
//!
//! No test leaves the machine: every server is a thread of this process on
//! 127.0.0.1 with a certificate authority made up for the test; host names
//! are `localhost` or under `.invalid`, which never resolve to anything
//! else.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod support;

mod build;
mod cancel;
mod contract;
mod failures;
mod limits;
mod redaction;
mod request;
mod response;
mod trust;
