//! What every transport test needs: a certificate authority of its own, a
//! local server, answers written byte for byte, and a client that trusts
//! only that authority.

pub mod http;
pub mod pki;
pub mod server;

use std::time::{Duration, Instant};

use kontofux_fints::blocking::Transport;
use kontofux_fints::transport::{Delivery, Error, Kind};
use kontofux_fints_http::{Builder, HttpsTransport};

pub use self::pki::{Authority, LOCAL};
pub use self::server::{Answer, Server};

/// The timeouts of the tests: short, so that the timeout tests are fast,
/// and long enough for a loaded machine to finish a local handshake.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// See [`CONNECT_TIMEOUT`].
pub const TIMEOUT: Duration = Duration::from_millis(1500);

/// A builder for `url` that trusts only `authority`, with the tests'
/// timeouts.
pub fn pinned(url: &str, authority: &Authority) -> Builder {
    HttpsTransport::builder(url)
        .without_platform_roots()
        .root_certificate(authority.root())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
}

/// A transport to `server` at `/pintan` that trusts only `authority`.
pub fn client(server: &Server, authority: &Authority) -> HttpsTransport {
    pinned(&server.url("/pintan"), authority).build().unwrap()
}

/// One round trip with the client message.
pub fn send(transport: &mut HttpsTransport) -> Result<Vec<u8>, Error> {
    transport.round_trip(&http::client_message())
}

/// One round trip against a fresh server for `authority` that answers each
/// connection as `answers` say; returns the result and what the server saw.
pub fn exchange(authority: &Authority, answers: Vec<Answer>) -> (Result<Vec<u8>, Error>, server::Seen) {
    let server = Server::tls(authority.server(&[LOCAL]), answers);
    let result = send(&mut client(&server, authority));
    let seen = server.finish().into_iter().next().unwrap_or_default();
    (result, seen)
}

/// The failure of a round trip that must fail, with its kind and delivery.
pub fn failure(result: Result<Vec<u8>, Error>) -> (Kind, Delivery, Error) {
    let error = result.expect_err("the round trip must fail");
    (error.kind(), error.delivery(), error)
}

/// How long `run` takes.
pub fn timed<T>(run: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let result = run();
    (result, start.elapsed())
}

/// Every message of an error and its sources, `Display` and `Debug`.
pub fn everything_said(error: &(dyn std::error::Error + 'static)) -> String {
    let mut said = format!("{error} {error:?}");
    let mut source = error.source();
    while let Some(next) = source {
        said.push_str(&format!(" {next} {next:?}"));
        source = next.source();
    }
    said
}
