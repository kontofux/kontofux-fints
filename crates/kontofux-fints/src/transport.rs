//! What the library needs from a transport, without being one.
//!
//! A transport moves one message to the bank and returns one message. The
//! traits live with the drivers ([`crate::client::Transport`],
//! [`crate::blocking::Transport`]); this module holds what they share: the
//! error type and the carrier encoding for HTTPS.
//!
//! # Contract for implementors
//!
//! Every rule has one reason; `kontofux-fints-testkit` checks them
//! (`contract::transport_contract`, feature `transport-contract`), so run
//! that check in the transport's own tests.
//!
//! 1. **Send each request at most once**: no automatic retry, no replay of a
//!    request on a pooled connection that was reset, no retry of HTTP/2 or
//!    of TLS early data (0-RTT). The record of orders lies above the
//!    transport ([`crate::store`]) and cannot see a duplicate below it: a
//!    payment sent twice may be executed twice.
//! 2. **Follow no redirect**: report a 3xx as [`Kind::Status`] with
//!    [`Delivery::Unknown`]. Following one would post the PIN and the order
//!    to another host.
//! 3. **`https` only**, with certificate validation always on, and **no
//!    proxy taken from the environment** (`HTTPS_PROXY` and the like): only
//!    one the application configures explicitly. PIN/TAN has no encryption
//!    of its own (PINTAN A); whoever terminates TLS reads the PIN.
//! 4. **[`Delivery::NotSent`] only when certain** that no byte of the
//!    request was written to the connection; anything else, a timeout or a
//!    reset after the first byte included, is [`Delivery::Unknown`]. After
//!    `NotSent` the driver may send the order again; after `Unknown` it
//!    reports [`crate::Error::InDoubt`] instead of inviting a blind retry.
//! 5. **Timeouts and a bound on the size of the response**, checked before
//!    decoding it ([`Kind::Timeout`], [`Kind::TooLarge`]): a bank that
//!    stalls or floods must not hang or exhaust the application.
//! 6. The request is a complete FinTS message and **contains the PIN**: do
//!    not log it; erase any copy (such as the base64 form) after sending.
//! 7. A blocking transport that can be interrupted honours the
//!    [`CancelToken`](crate::cancel::CancelToken) of
//!    [`round_trip_cancellable`](crate::blocking::Transport::round_trip_cancellable)
//!    and reports [`Kind::Cancelled`], with the delivery of rule 4.

use std::fmt;

/// A transport failure.
#[derive(Debug)]
pub struct Error {
    kind: Kind,
    delivery: Delivery,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

/// What went wrong in the transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// No connection could be established.
    Connect,
    /// The TLS handshake or certificate validation failed.
    Tls,
    /// A timeout expired.
    Timeout,
    /// The server answered with this HTTP status instead of a message.
    Status(u16),
    /// The response is not a validly encoded message.
    Decode,
    /// The response is larger than the transport accepts.
    TooLarge,
    /// Reading or writing failed after the connection was established.
    Io,
    /// The application cancelled the call ([`crate::cancel`]).
    Cancelled,
    /// Anything else.
    Other,
}

/// Whether the request may have reached the bank.
///
/// This enum is complete by definition: a transport either knows that nothing
/// left, or it does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Nothing was transmitted. Sending again cannot duplicate anything.
    NotSent,
    /// The request, or part of it, may have been transmitted.
    Unknown,
}

impl Error {
    /// A failure of `kind`, with what is known about delivery.
    pub fn new(kind: Kind, delivery: Delivery) -> Self {
        Self { kind, delivery, source: None }
    }

    /// Attaches the underlying error.
    pub fn with_source(mut self, source: impl Into<Box<dyn std::error::Error + Send + Sync + 'static>>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// What went wrong.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether the request may have reached the bank.
    pub fn delivery(&self) -> Delivery {
        self.delivery
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            Kind::Connect => f.write_str("could not connect to the bank"),
            Kind::Tls => f.write_str("TLS failure"),
            Kind::Timeout => f.write_str("timeout"),
            Kind::Status(status) => write!(f, "the server answered with HTTP status {status}"),
            Kind::Decode => f.write_str("the response is not a validly encoded message"),
            Kind::TooLarge => f.write_str("the response is too large"),
            Kind::Io => f.write_str("input/output failure"),
            Kind::Cancelled => f.write_str("cancelled"),
            Kind::Other => f.write_str("transport failure"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_deref().map(|source| source as &(dyn std::error::Error + 'static))
    }
}

/// The carrier encoding of FinTS over HTTPS.
///
/// PIN/TAN has no encryption on protocol level and therefore requires HTTPS
/// (PINTAN A). A message is filtered completely with MIME Base64 (filter
/// function `MIM`, Formals data dictionary) and sent as the body of one
/// HTTP POST; the response body is encoded the same way. These pure functions
/// let every transport agree on the details: `kontofux-fints-http` uses
/// them, and so should a transport of the application's own. They are the
/// same codec the library uses for base64 documents in bank answers.
///
/// The encoded request holds the PIN like the message itself: erase it
/// after sending (rule 6 of the module's contract).
pub mod http {
    use super::{Delivery, Error, Kind};
    use crate::base64::{self, Base64Error};

    /// Encodes a message as the body of an HTTP request: standard Base64 with
    /// padding, without line breaks.
    ///
    /// The result contains whatever the message contains, including the PIN.
    pub fn encode(message: &[u8]) -> Vec<u8> {
        base64::encode(message)
    }

    /// Decodes the body of an HTTP response into a message of at most
    /// `max_len` bytes.
    ///
    /// Tolerant where servers are known to vary: ASCII white space (line
    /// breaks) is skipped and padding may be missing. Any other character,
    /// data after padding or a dangling character is an error. Because a
    /// response exists, the request was delivered: errors carry
    /// [`Delivery::Unknown`].
    ///
    /// # Errors
    ///
    /// [`Error`] with [`Kind::Decode`] if the body is not base64, with
    /// [`Kind::TooLarge`] if it decodes to more than `max_len` bytes; both
    /// with [`Delivery::Unknown`].
    pub fn decode(body: &[u8], max_len: usize) -> Result<Vec<u8>, Error> {
        base64::decode(body, max_len).map_err(|error| match error {
            Base64Error::Malformed => Error::new(Kind::Decode, Delivery::Unknown),
            Base64Error::TooLarge => Error::new(Kind::TooLarge, Delivery::Unknown),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::http::{decode, encode};
    use super::*;

    /// The test vectors of RFC 4648, section 10.
    const VECTORS: [(&str, &str); 7] = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];

    #[test]
    fn base64_matches_the_rfc_vectors_in_both_directions() {
        for (plain, encoded) in VECTORS {
            assert_eq!(encode(plain.as_bytes()), encoded.as_bytes(), "{plain}");
            assert_eq!(decode(encoded.as_bytes(), 16).unwrap(), plain.as_bytes(), "{encoded}");
        }
    }

    #[test]
    fn every_byte_value_round_trips() {
        let all: Vec<u8> = (0..=255).collect();
        for len in [254, 255, 256] {
            let message = &all[..len];
            assert_eq!(decode(&encode(message), len).unwrap(), message);
        }
        assert_eq!(encode(&[0xFB, 0xFF]), b"+/8=");
    }

    #[test]
    fn decoding_tolerates_line_breaks_and_missing_padding() {
        assert_eq!(decode(b"Zm9v\r\nYmFy\r\n", 16).unwrap(), b"foobar");
        assert_eq!(decode(b"Zm9vYg", 16).unwrap(), b"foob");
        assert_eq!(decode(b" Zg = = ", 16).unwrap(), b"f");
    }

    #[test]
    fn decoding_refuses_malformed_input() {
        for malformed in ["Zm9v!", "Zg==Zg==", "Z", "Zm9vY", "Zh==", "Zm9="] {
            let error = decode(malformed.as_bytes(), 16).unwrap_err();
            assert_eq!((error.kind(), error.delivery()), (Kind::Decode, Delivery::Unknown), "{malformed}");
        }
    }

    #[test]
    fn decoding_stops_at_the_size_limit() {
        assert_eq!(decode(b"Zm9vYmFy", 6).unwrap(), b"foobar");
        assert_eq!(decode(b"Zm9vYmFy", 5).unwrap_err().kind(), Kind::TooLarge);
        assert_eq!(decode(b"Zg==", 0).unwrap_err().kind(), Kind::TooLarge);
    }

    #[test]
    fn errors_expose_kind_delivery_and_source() {
        let error = Error::new(Kind::Status(503), Delivery::Unknown).with_source("gateway timeout");
        assert_eq!(error.kind(), Kind::Status(503));
        assert_eq!(error.delivery(), Delivery::Unknown);
        assert_eq!(error.to_string(), "the server answered with HTTP status 503");
        assert_eq!(std::error::Error::source(&error).unwrap().to_string(), "gateway timeout");
    }
}
