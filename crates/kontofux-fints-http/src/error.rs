//! Why a transport could not be built, and how a failed round trip is told
//! to the driver.

use std::{fmt, io};

use kontofux_fints::transport::{Delivery, Error, Kind};

/// Why [`crate::Builder::build`] refused to build a transport. Nothing was
/// sent.
#[derive(Debug)]
#[non_exhaustive]
pub enum BuildError {
    /// The URL's scheme is not `https`. FinTS with PIN/TAN is only allowed
    /// over TLS [PINTAN A]; plain `http` is never accepted.
    NotHttps,
    /// The URL cannot be read, has no host, names a user or a fragment, or
    /// its host is not ASCII.
    InvalidUrl,
    /// The `User-Agent` contains a character other than visible ASCII and
    /// space.
    InvalidUserAgent,
    /// A timeout is zero.
    InvalidTimeout,
    /// An added root certificate is not a DER-encoded X.509 certificate.
    /// The index is its position among the added roots, from 0.
    InvalidCertificate {
        /// The position of the certificate among the added roots.
        index: usize,
    },
    /// The platform's trust store is switched off and no root certificate
    /// was added: no server could be trusted.
    NoRoots,
    /// Root certificates were added on a platform whose verifier cannot add
    /// roots (Android). Trust only the added roots there.
    ExtraRootsUnsupported,
    /// The operating system's certificate verifier could not be set up.
    Verifier(Box<dyn std::error::Error + Send + Sync + 'static>),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotHttps => f.write_str("the bank's address must be an https URL"),
            Self::InvalidUrl => f.write_str("the bank's address is not a valid URL"),
            Self::InvalidUserAgent => f.write_str("the user agent may contain visible ASCII and spaces only"),
            Self::InvalidTimeout => f.write_str("a timeout must be longer than zero"),
            Self::InvalidCertificate { index } => write!(f, "root certificate {index} is not a certificate"),
            Self::NoRoots => f.write_str("no root certificate to trust"),
            Self::ExtraRootsUnsupported => f.write_str("this platform's verifier cannot add root certificates"),
            Self::Verifier(_) => f.write_str("the platform's certificate verifier could not be set up"),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Verifier(source) => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// A failed step of a round trip: its [`Kind`] and what caused it. Whether
/// the request may have left is decided by the step that failed
/// ([`Failure::into_error`]).
///
/// The cause is an I/O or TLS error or a fixed description, never bytes of
/// the request or the answer.
#[derive(Debug)]
pub(crate) struct Failure {
    kind: Kind,
    cause: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

impl Failure {
    fn new(kind: Kind, cause: impl Into<Box<dyn std::error::Error + Send + Sync + 'static>>) -> Self {
        Self { kind, cause: Some(cause.into()) }
    }

    /// The answer breaks the HTTP syntax as described.
    pub(crate) fn malformed(what: &'static str) -> Self {
        Self::new(Kind::Decode, Detail(what))
    }

    /// The described part of the answer exceeds its bound.
    pub(crate) fn too_large(what: &'static str) -> Self {
        Self::new(Kind::TooLarge, Detail(what))
    }

    /// The connection ended before the answer was complete.
    pub(crate) fn closed() -> Self {
        Self::new(Kind::Io, Detail("the connection closed before the answer was complete"))
    }

    /// The server answered with a final status other than `2xx`. The
    /// answer's body is not read, so it cannot end up anywhere.
    pub(crate) fn status(code: u16) -> Self {
        Self { kind: Kind::Status(code), cause: None }
    }

    /// No connection could be made (`cause` of [`Kind::Connect`]), unless the
    /// deadline expired or the round trip was cancelled.
    pub(crate) fn connect(cause: io::Error) -> Self {
        Self::timeout_or(Kind::Connect, cause)
    }

    /// The TLS handshake failed, unless the deadline expired or the round
    /// trip was cancelled.
    pub(crate) fn handshake(cause: io::Error) -> Self {
        Self::timeout_or(Kind::Tls, cause)
    }

    /// Sending or receiving failed, unless the deadline expired or the round
    /// trip was cancelled.
    pub(crate) fn io(cause: io::Error) -> Self {
        Self::timeout_or(Kind::Io, cause)
    }

    /// The TLS connection could not even be set up for this server name.
    pub(crate) fn tls(cause: rustls::Error) -> Self {
        Self::new(Kind::Tls, cause)
    }

    /// `kind`, unless the deadline expired or the round trip was cancelled.
    fn timeout_or(kind: Kind, cause: io::Error) -> Self {
        let kind = match () {
            () if crate::cancel::is_cancelled(&cause) => Kind::Cancelled,
            () if cause.kind() == io::ErrorKind::TimedOut => Kind::Timeout,
            () => kind,
        };
        Self::new(kind, cause)
    }

    /// The failure as the driver receives it.
    pub(crate) fn into_error(self, delivery: Delivery) -> Error {
        let error = Error::new(self.kind, delivery);
        match self.cause {
            Some(cause) => error.with_source(cause),
            None => error,
        }
    }

    /// What went wrong.
    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }
}

/// A fixed description of what went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Detail(&'static str);

impl fmt::Display for Detail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Detail {}
