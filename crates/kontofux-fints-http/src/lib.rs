//! The default HTTPS transport for the [`kontofux_fints`] client library:
//! one FinTS message out, one message back, over TLS, blocking.
//!
//! ```no_run
//! use kontofux_fints::blocking::Access;
//! use kontofux_fints::setup::Setup;
//! use kontofux_fints_http::HttpsTransport;
//!
//! fn access(setup: Setup) -> Result<Access<HttpsTransport>, kontofux_fints_http::BuildError> {
//!     // The address of the bank's PIN/TAN access, from its parameter data
//!     // or a bank directory; always `https`.
//!     let transport = HttpsTransport::builder("https://fints.beispielbank.invalid/pintan")
//!         .limits(setup.limits())
//!         .build()?;
//!     Ok(Access::builder(setup, transport).build())
//! }
//! ```
//!
//! # What goes over the wire
//!
//! PIN/TAN has no encryption on the protocol level and therefore requires
//! TLS [PINTAN A], announced as communication service 3 (`https`) in the
//! bank's `HIKOM` [Formals I.4.1.1]. The whole message is filtered with MIME
//! Base64 (filter function `MIM`, [Formals data dictionary,
//! "Filterfunktion"]). The HTTP convention itself is not written down in the
//! standard (RESEARCH R 12, marked as prior art); this crate uses the one
//! banks accept:
//!
//! - one `POST` per message to the configured path, HTTP/1.1, a new
//!   connection for every message (`Connection: close`; TLS sessions are
//!   resumed, so the handshake stays short);
//! - the request body is the message in standard Base64 with padding and
//!   without line breaks ([`kontofux_fints::transport::http::encode`]), with
//!   `Content-Type: text/plain; charset=US-ASCII` ([`CONTENT_TYPE`]),
//!   `Content-Length`, `Host` and a neutral `User-Agent`;
//! - the response body is decoded tolerantly (line breaks, missing padding:
//!   [`kontofux_fints::transport::http::decode`]); `Content-Length`,
//!   `Transfer-Encoding: chunked` and a body ended by closing the connection
//!   are understood, informational `1xx` answers are skipped. A body ended
//!   by closing must end with TLS' `close_notify`, so that a cut connection
//!   is not taken for a complete answer. A body whose end its framing
//!   tells (`Content-Length`, chunked) is complete without it: some bank
//!   front ends close the connection without `close_notify`, and nothing is
//!   read past the body's end. Header fields are read strictly
//!   (RFC 9112): folded lines, a transfer coding other than `chunked` or
//!   conflicting lengths are [`Kind::Decode`].
//!
//! # Security properties
//!
//! - **`https` only.** A URL with another scheme is refused when the
//!   transport is built ([`BuildError::NotHttps`]); a server that does not
//!   speak TLS fails the handshake ([`Kind::Tls`]).
//! - **Certificates are always checked**, by the operating system's verifier
//!   and trust store (`rustls-platform-verifier`). TLS 1.2 or 1.3 with
//!   rustls' default provider (`aws-lc-rs`) and its cipher suites, the
//!   post-quantum hybrid key exchange `X25519MLKEM768` preferred where the
//!   server offers it, no early data. There is no way to switch the check
//!   off, not even behind a feature. A private server (a
//!   test server, a company's intercepting proxy) is trusted by adding its
//!   root certificate ([`Builder::root_certificate`]);
//!   [`Builder::without_platform_roots`] trusts only the added roots
//!   (pinning).
//! - **No redirects.** An answer `3xx` is [`Kind::Status`]: following it
//!   would send a message containing the PIN to an address the user never
//!   confirmed. The bank's address changes through its parameter data or the
//!   application's settings, knowingly.
//! - **Bounded.** A connect timeout and a total timeout for the whole round
//!   trip ([`Builder::connect_timeout`], [`Builder::timeout`]), enforced on
//!   every read and write, so that an answer trickling in cannot stretch it,
//!   and on resolving the host name. A host's addresses are tried with the
//!   address families alternating, the next attempt starting 250 ms after
//!   the one before unless that one connected (RFC 8305), so a dead IPv6
//!   route does not cost the whole connect timeout; the head of
//!   an answer (status line and header fields) to [`MAX_HEAD_LEN`] bytes,
//!   its body to the size the access's
//!   [`Limits`](kontofux_fints::limits::Limits) allow for a message
//!   ([`Builder::limits`]), while reading and before anything is decoded.
//! - **Nothing implicit.** No cookies, no compression, no proxy from the
//!   environment, no connection kept open, no logging. The request contains
//!   the PIN: the transport keeps no copy after the round trip and erases
//!   its encoded form. `Debug` shows the address and the options, never a
//!   message.
//!
//! - **Interruptible.** [`Transport::round_trip_cancellable`](kontofux_fints::blocking::Transport::round_trip_cancellable),
//!   which the blocking driver calls with the access's
//!   [`CancelToken`](kontofux_fints::cancel::CancelToken), notices a
//!   cancellation within 50 ms while resolving, connecting, in the
//!   handshake, while writing and while waiting for the answer. A
//!   connection attempt or a resolver still running then ends on its
//!   thread by its own timeout, its result unused.
//!
//! # What the driver learns from a failure
//!
//! Every failure is a [`kontofux_fints::transport::Error`] with a [`Kind`]
//! and a [`Delivery`]. `Delivery::NotSent` is said only when it is certain
//! that no byte of the request reached the server; the driver then keeps the
//! dialog and the call can be made again (ARCHITECTURE §12.1). Everything
//! after the first byte of the request was written is `Delivery::Unknown`:
//! for an order, the driver reports that it may or may not have been
//! executed.
//!
//! | What happened | [`Kind`] | [`Delivery`] |
//! |---|---|---|
//! | the host name does not resolve, the connection is refused or cannot be made | `Connect` | `NotSent` |
//! | the connect timeout expires (resolving, connecting), or the total timeout during the handshake | `Timeout` | `NotSent` |
//! | the TLS handshake fails: untrusted or wrong certificate, no TLS at all | `Tls` | `NotSent` |
//! | sending or receiving fails, or the connection closes before the answer is complete | `Io` | `Unknown` |
//! | the total timeout expires after sending began | `Timeout` | `Unknown` |
//! | the server answers with a status other than `2xx` (redirects included) | `Status(code)` | `Unknown` |
//! | the answer's head or body exceeds its bound | `TooLarge` | `Unknown` |
//! | the answer is not HTTP, or its body is not Base64 | `Decode` | `Unknown` |
//! | the application cancelled the round trip before a byte of the request was written | `Cancelled` | `NotSent` |
//! | the application cancelled the round trip after that | `Cancelled` | `Unknown` |
//!
//! # Not in this crate
//!
//! An async transport: the async driver takes any
//! [`kontofux_fints::client::Transport`], which an application builds on the
//! HTTP client of its runtime with the same convention and the pure
//! [`kontofux_fints::transport::http`] functions. A proxy (`CONNECT`) is not
//! supported yet.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

mod address;
mod builder;
mod cancel;
mod connect;
mod deadline;
mod error;
mod request;
mod response;
mod tls;
mod transport;

pub use kontofux_fints::transport::{Delivery, Kind};

pub use crate::builder::Builder;
pub use crate::error::BuildError;
pub use crate::transport::HttpsTransport;

/// The `Content-Type` of every request: the body is the message filtered
/// with MIME Base64, which is US-ASCII text.
pub const CONTENT_TYPE: &str = "text/plain; charset=US-ASCII";

/// The largest head of an answer (status lines, informational answers
/// included, and header fields) the transport reads. A bank's answer has a
/// handful of header fields; anything near this bound is not one.
pub const MAX_HEAD_LEN: usize = 32 * 1024;

/// Not part of the API: the entry points of the fuzz targets (`fuzz/` in
/// the repository). They may change or go away in any release.
#[doc(hidden)]
pub mod fuzzing {
    /// Reads `input` as the bytes a server sent, as a round trip does after
    /// the request: the body of a final `2xx` answer, at most
    /// `max_body_len` bytes, or the kind of failure.
    pub fn read_answer(mut input: &[u8], max_body_len: usize) -> Result<Vec<u8>, kontofux_fints::transport::Kind> {
        crate::response::read_answer(&mut input, max_body_len).map_err(|failure| failure.kind())
    }
}
