//! The transport: one HTTPS round trip per FinTS message.

use std::fmt;
use std::io::{BufReader, Write};
use std::sync::Arc;
use std::time::Duration;

use kontofux_fints::blocking::Transport;
use kontofux_fints::cancel::CancelToken;
use kontofux_fints::transport::{Delivery, Error, http};
use rustls::ClientConfig;

use crate::address::Address;
use crate::connect::{self, Stream};
use crate::deadline::Deadline;
use crate::error::Failure;
use crate::{request, response};

/// The blocking HTTPS transport: a [`kontofux_fints::blocking::Transport`]
/// that posts each message to one bank address.
///
/// Built once per bank access ([`HttpsTransport::builder`]) and given to the
/// access, which owns it. Each round trip opens its own connection and
/// closes it again; the TLS configuration, including resumable sessions, is
/// kept and shared by clones.
///
/// It holds no message between round trips, and `Debug` shows the address
/// and the options only.
#[derive(Clone)]
pub struct HttpsTransport {
    url: String,
    address: Address,
    tls: Arc<ClientConfig>,
    user_agent: String,
    connect_timeout: Duration,
    timeout: Duration,
    max_message_len: usize,
}

/// The checked options a transport is made of ([`crate::Builder::build`]).
pub(crate) struct Parts {
    pub(crate) url: String,
    pub(crate) address: Address,
    pub(crate) tls: Arc<ClientConfig>,
    pub(crate) user_agent: String,
    pub(crate) connect_timeout: Duration,
    pub(crate) timeout: Duration,
    pub(crate) max_message_len: usize,
}

impl HttpsTransport {
    /// A transport to `url` with the default options:
    /// `HttpsTransport::builder(url).build()`.
    ///
    /// # Errors
    ///
    /// As [`crate::Builder::build`].
    pub fn new(url: &str) -> Result<Self, crate::BuildError> {
        Self::builder(url).build()
    }

    /// Starts a transport to `url`, the address of the bank's PIN/TAN
    /// access (`https://host[:port]/path`), with the default options.
    pub fn builder(url: &str) -> crate::Builder {
        crate::Builder::new(url)
    }

    pub(crate) fn from_parts(parts: Parts) -> Self {
        let Parts { url, address, tls, user_agent, connect_timeout, timeout, max_message_len } = parts;
        Self { url, address, tls, user_agent, connect_timeout, timeout, max_message_len }
    }

    /// The address every message is posted to, as given.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The connect timeout in effect.
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// The total timeout of a round trip in effect.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// The largest message an answer may decode to.
    pub fn max_message_len(&self) -> usize {
        self.max_message_len
    }

    /// One round trip, cancellable if `cancel` is given.
    fn exchange(&self, request: &[u8], cancel: Option<&CancelToken>) -> Result<Vec<u8>, Error> {
        let deadline = Deadline::after(self.timeout);
        let mut stream = crate::cancel::check(cancel)
            .map_err(Failure::connect)
            .and_then(|()| connect::open(&self.address, &self.tls, self.connect_timeout, deadline, cancel))
            .map_err(|failure| failure.into_error(Delivery::NotSent))?;
        self.send(&mut stream, request)?;
        let body =
            response::read_answer(&mut BufReader::new(&mut stream), response::max_body_len(self.max_message_len))
                .map_err(|failure| failure.into_error(Delivery::Unknown))?;
        http::decode(&body, self.max_message_len)
    }

    /// Writes the whole request. Until a byte of it reached the socket, a
    /// failure is `NotSent`.
    fn send(&self, stream: &mut Stream, message: &[u8]) -> Result<(), Error> {
        let request = request::encode(&self.address, &self.user_agent, message);
        stream.write_all(&request).and_then(|()| stream.flush()).map_err(|cause| {
            let delivery = if stream.sock.wrote() { Delivery::Unknown } else { Delivery::NotSent };
            Failure::io(cause).into_error(delivery)
        })
    }
}

impl Transport for HttpsTransport {
    /// Posts `request` and returns the bank's message. See the crate
    /// documentation for the wire format and for the [`Kind`] and
    /// [`Delivery`] of each failure.
    ///
    /// [`Kind`]: kontofux_fints::transport::Kind
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, Error> {
        self.exchange(request, None)
    }

    /// As [`HttpsTransport::round_trip`], given up within moments of
    /// `cancel` being cancelled: while resolving, connecting, in the
    /// handshake, while writing and while waiting for the answer. The
    /// failure is [`Kind::Cancelled`](kontofux_fints::transport::Kind::Cancelled),
    /// [`Delivery::NotSent`] until a byte of the request was written and
    /// [`Delivery::Unknown`] from then on.
    fn round_trip_cancellable(&mut self, request: &[u8], cancel: &CancelToken) -> Result<Vec<u8>, Error> {
        self.exchange(request, Some(cancel))
    }
}

/// The address and the options; never a message.
impl fmt::Debug for HttpsTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsTransport")
            .field("url", &self.url)
            .field("connect_timeout", &self.connect_timeout)
            .field("timeout", &self.timeout)
            .field("max_message_len", &self.max_message_len)
            .field("user_agent", &self.user_agent)
            .finish_non_exhaustive()
    }
}
