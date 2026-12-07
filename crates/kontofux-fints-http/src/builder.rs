//! The options of a transport and their checks.

use std::fmt;
use std::time::Duration;

use kontofux_fints::limits::Limits;

use crate::address::Address;
use crate::error::BuildError;
use crate::tls;
use crate::transport::{HttpsTransport, Parts};

/// Builds an [`HttpsTransport`]: [`HttpsTransport::builder`].
///
/// Every option has a safe default; nothing here can weaken the certificate
/// check. The values are checked by [`Builder::build`], which also reads the
/// URL.
#[derive(Clone)]
pub struct Builder {
    pub(crate) url: String,
    pub(crate) connect_timeout: Duration,
    pub(crate) timeout: Duration,
    pub(crate) max_message_len: usize,
    pub(crate) user_agent: String,
    pub(crate) roots: Vec<Vec<u8>>,
    pub(crate) platform_roots: bool,
}

impl Builder {
    /// How long establishing the TCP connection may take, per address the
    /// host name resolves to.
    pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

    /// How long a whole round trip may take: connecting, the TLS handshake,
    /// sending, the bank's work and receiving. Generous, because some banks
    /// take long for large statements.
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

    /// The `User-Agent` sent unless the application sets its own: it names
    /// the transport, not the application, the user or a version.
    pub const DEFAULT_USER_AGENT: &'static str = "kontofux-fints-http";

    pub(crate) fn new(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            connect_timeout: Self::DEFAULT_CONNECT_TIMEOUT,
            timeout: Self::DEFAULT_TIMEOUT,
            max_message_len: Limits::default().max_message_len(),
            user_agent: Self::DEFAULT_USER_AGENT.to_owned(),
            roots: Vec::new(),
            platform_roots: true,
        }
    }

    /// Sets the connect timeout ([`Self::DEFAULT_CONNECT_TIMEOUT`]). It
    /// applies to resolving the host name and to each connection attempt
    /// (attempts to further addresses overlap, see the crate
    /// documentation), within the total timeout.
    ///
    /// Not every system reports a refused connection at once: Windows
    /// repeats the attempt for a second or two first. A timeout shorter
    /// than that expires meanwhile, and the failure is `Kind::Timeout`
    /// instead of `Kind::Connect` (both `Delivery::NotSent`).
    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Sets the total timeout of a round trip ([`Self::DEFAULT_TIMEOUT`]).
    /// When it expires before the first byte of the request was sent, the
    /// failure is `Delivery::NotSent`; afterwards `Delivery::Unknown`.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Bounds the answer by the largest message the access accepts
    /// ([`Limits::max_message_len`]; default: that of
    /// `Limits::default()`). Pass the setup's limits
    /// (`Setup::limits`) so that the transport refuses what the engine
    /// would refuse anyway, before reading all of it.
    ///
    /// The body of the answer is the message's Base64 form: it may be at
    /// most four thirds of the message, plus one sixteenth of that and a
    /// final line break for the line breaks some banks add. A larger body is
    /// refused while it is read, an announced one before
    /// ([`crate::Kind::TooLarge`]); so is a body that decodes to more than
    /// the message bound.
    #[must_use]
    pub fn limits(mut self, limits: &Limits) -> Self {
        self.max_message_len = limits.max_message_len();
        self
    }

    /// Sets the `User-Agent` ([`Self::DEFAULT_USER_AGENT`]). Visible ASCII
    /// and spaces only: anything else is refused by [`Self::build`]
    /// ([`BuildError::InvalidUserAgent`]).
    #[must_use]
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Trusts the root certificate `der` (DER-encoded X.509) in addition to
    /// the operating system's trust store: for a test server, or a company's
    /// proxy that inspects TLS. Call it once per certificate.
    ///
    /// Not supported on Android, where the platform verifier cannot add
    /// roots: there, [`Self::build`] refuses it unless
    /// [`Self::without_platform_roots`] is set as well.
    #[must_use]
    pub fn root_certificate(mut self, der: impl Into<Vec<u8>>) -> Self {
        self.roots.push(der.into());
        self
    }

    /// Trusts only the certificates given with [`Self::root_certificate`],
    /// not the operating system's trust store: pinning a bank to the root it
    /// is known to use, or a test against a private server. Without any root
    /// certificate, [`Self::build`] fails with [`BuildError::NoRoots`].
    #[must_use]
    pub fn without_platform_roots(mut self) -> Self {
        self.platform_roots = false;
        self
    }

    /// Checks the options, reads the URL and prepares TLS. No connection is
    /// made and no name is resolved; that happens in each round trip.
    ///
    /// # Errors
    ///
    /// - [`BuildError::NotHttps`]: the URL's scheme is not `https`;
    /// - [`BuildError::InvalidUrl`]: the URL cannot be read, has no host,
    ///   names a user or a fragment, has a host that is not ASCII (use its
    ///   `xn--` form), a port that is not 1 to 65535, or a character in its
    ///   path or query that is not visible ASCII (percent-encode it);
    /// - [`BuildError::InvalidUserAgent`], [`BuildError::InvalidTimeout`]
    ///   (zero), [`BuildError::InvalidCertificate`] (an added root that is
    ///   not a certificate), [`BuildError::NoRoots`],
    ///   [`BuildError::ExtraRootsUnsupported`];
    /// - [`BuildError::Verifier`]: the platform's verifier could not be set
    ///   up, for example because the system has no trust store.
    pub fn build(self) -> Result<HttpsTransport, BuildError> {
        let address = Address::parse(&self.url)?;
        if !self.user_agent.bytes().all(|byte| matches!(byte, b' '..=b'~')) {
            return Err(BuildError::InvalidUserAgent);
        }
        if self.connect_timeout.is_zero() || self.timeout.is_zero() {
            return Err(BuildError::InvalidTimeout);
        }
        let tls = tls::client_config(&self.roots, self.platform_roots)?;
        Ok(HttpsTransport::from_parts(Parts {
            url: self.url,
            address,
            tls,
            user_agent: self.user_agent,
            connect_timeout: self.connect_timeout,
            timeout: self.timeout,
            max_message_len: self.max_message_len,
        }))
    }
}

/// The options; the added roots by number only.
impl fmt::Debug for Builder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Builder")
            .field("url", &self.url)
            .field("connect_timeout", &self.connect_timeout)
            .field("timeout", &self.timeout)
            .field("max_message_len", &self.max_message_len)
            .field("user_agent", &self.user_agent)
            .field("roots", &self.roots.len())
            .field("platform_roots", &self.platform_roots)
            .finish()
    }
}
