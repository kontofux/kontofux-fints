//! The transport contract (`kontofux_fints::transport`, "Contract for
//! implementors"), checked against a local TLS server.

mod server;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::Duration;

use kontofux_fints::transport::http::{decode, encode};
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::{blocking, client};

use self::server::{Action, Seen, Server, closed_port};
use super::Violation;
use crate::executor::block_on;

const ONCE: &str = "1. send each request at most once";
const NO_REDIRECT: &str = "2. follow no redirect: a 3xx is `Kind::Status` with `Delivery::Unknown`";
const NOT_SENT: &str = "4. `Delivery::NotSent` only when certain, `Unknown` otherwise";
const BOUNDS: &str = "5. timeouts and a bound on the size of the response";
const ROUND_TRIP: &str = "a message is posted as Base64 and the answer's Base64 decoded";
const STATUS: &str = "a status other than 2xx is `Kind::Status` with `Delivery::Unknown`";

/// How long a held connection waits, a multiple of [`Endpoint::timeout`].
const HOLD: Duration = Duration::from_secs(4);

/// What a transport under test is to be built for: the URL of the local
/// server, the root it must trust, and the bounds it must keep.
#[derive(Debug, Clone)]
pub struct Endpoint {
    url: String,
    timeout: Duration,
    max_message_len: usize,
}

impl Endpoint {
    fn new(url: String) -> Self {
        Self { url, timeout: Duration::from_secs(1), max_message_len: 64 * 1024 }
    }

    /// The URL to post to: `https://127.0.0.1:<port>/…`.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The root certificate (DER) to trust, **instead of** the platform's:
    /// the test PKI of this crate. Never trust it outside tests: its server
    /// key is public.
    pub fn root_certificate(&self) -> &'static [u8] {
        server::ROOT
    }

    /// The timeout for the whole round trip (1 s).
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// The largest message the transport accepts in an answer (64 KiB).
    pub fn max_message_len(&self) -> usize {
        self.max_message_len
    }
}

/// Checks that the transports `make` builds keep the transport contract,
/// against a local TLS server.
///
/// `make` builds a transport for the [`Endpoint`]: its URL, trusting its
/// root certificate only, with its timeout and size bound; nothing else
/// configured (in particular no proxy). It is called once per case. The
/// cases: (a) a normal round trip; (b) the connection closed after the
/// request was read: `Delivery::Unknown`, exactly one request; (c) a 307 to
/// another server: `Kind::Status(307)`, `Unknown`, nobody at the target;
/// (d) a 500: `Kind::Status(500)`, one request; (e) an answer beyond the
/// size bound: `Kind::TooLarge`; (f) a server that does not answer:
/// `Kind::Timeout`, `Unknown`; (g) a closed port: `NotSent`; (h) a second
/// request on a kept-alive connection that the server closes after reading
/// it: `Unknown`, and not sent again on a new connection.
///
/// Not checked, because a test cannot observe it safely: that no proxy is
/// taken from the environment and that `http` URLs are refused (rule 3),
/// and that the request is not logged (rule 6). Takes about two seconds:
/// (f) waits for the timeout.
///
/// # Errors
///
/// The first rule the transport breaks.
pub fn transport_contract<T: blocking::Transport>(mut make: impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    block_on(transport_contract_async(|endpoint| Ready(make(endpoint))))
}

/// [`transport_contract`] for an async transport: await it in the
/// transport's runtime.
///
/// # Errors
///
/// The first rule the transport breaks.
pub async fn transport_contract_async<T: client::Transport>(
    mut make: impl FnMut(&Endpoint) -> T,
) -> Result<(), Violation> {
    round_trip(&mut make).await?;
    closed_after_reading(&mut make).await?;
    redirect(&mut make).await?;
    server_error(&mut make).await?;
    too_large(&mut make).await?;
    silence(&mut make).await?;
    closed_port_is_not_sent(&mut make).await?;
    kept_alive_and_closed(&mut make).await
}

/// A blocking transport as an async one whose futures are ready at once.
struct Ready<T>(T);

impl<T: blocking::Transport> client::Transport for Ready<T> {
    fn round_trip(&mut self, request: &[u8]) -> impl Future<Output = Result<Vec<u8>, transport::Error>> {
        std::future::ready(self.0.round_trip(request))
    }
}

/// The message the tests send: with the bytes 0x00 and 0xFF and a stand-in
/// for the PIN.
fn request() -> Vec<u8> {
    let mut message = b"HNHBK:1:3+000000000100+300+0+1'HNSHA:2:2+1++PIN0000'HIBIN:3:1+@4@".to_vec();
    message.extend_from_slice(&[0x00, 0xFF, 0x40, 0x27]);
    message.extend_from_slice(b"'HNHBS:4:1+1'");
    message
}

/// The answer message of the server.
fn answer() -> Vec<u8> {
    b"HNHBK:1:3+000000000060+300+DIALOG+1'HIRMG:2:2+0010::OK'HNHBS:3:1+1'".to_vec()
}

/// An HTTP/1.1 response with `status`, extra header lines and `body`.
fn response(status: u16, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut response = format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\n", body.len()).into_bytes();
    for header in headers {
        response.extend_from_slice(header.as_bytes());
        response.extend_from_slice(b"\r\n");
    }
    response.extend_from_slice(b"\r\n");
    response.extend_from_slice(body);
    response
}

fn ok(message: &[u8], connection: &str) -> Vec<u8> {
    response(200, &["Content-Type: text/plain", connection], &encode(message))
}

fn set_up(error: String) -> Violation {
    Violation::new("test set-up", error)
}

/// One round trip with a fresh transport against `server`.
async fn send<T: client::Transport>(
    make: &mut impl FnMut(&Endpoint) -> T,
    url: String,
) -> Result<Vec<u8>, transport::Error> {
    make(&Endpoint::new(url)).round_trip(&request()).await
}

/// The failure a case expects, or the violation of `rule`.
fn failure(result: Result<Vec<u8>, transport::Error>, rule: &'static str) -> Result<transport::Error, Violation> {
    result.map_or_else(Ok, |_| Err(Violation::new(rule, "the round trip succeeded")))
}

fn expect(rule: &'static str, holds: bool, found: impl FnOnce() -> String) -> Result<(), Violation> {
    if holds { Ok(()) } else { Err(Violation::new(rule, found())) }
}

fn requests(seen: &Seen) -> usize {
    seen.requests.load(Ordering::SeqCst)
}

async fn round_trip<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let server =
        Server::start(vec![vec![Action::Respond(ok(&answer(), "Connection: close"))]], vec![]).map_err(set_up)?;
    let result = send(make, server.url("/fints")).await;
    let seen = server.finish();
    let answered = result.map_err(|error| Violation::new(ROUND_TRIP, format!("failed: {error:?}")))?;
    expect(ROUND_TRIP, answered == answer(), || "the answer differs from the server's message".to_owned())?;
    let line = seen.first_line.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default();
    expect(ROUND_TRIP, line.starts_with("POST "), || format!("request line {line:?}"))?;
    let body = seen.first_body.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default();
    let sent = decode(&body, request().len()).ok();
    expect(ROUND_TRIP, sent == Some(request()), || "the body is not the request in Base64".to_owned())?;
    expect(ONCE, requests(&seen) == 1, || format!("{} requests", requests(&seen)))
}

async fn closed_after_reading<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let server = Server::start(vec![], vec![Action::Close]).map_err(set_up)?;
    let result = send(make, server.url("/fints")).await;
    let seen = server.finish();
    let error = failure(result, NOT_SENT)?;
    expect(NOT_SENT, error.delivery() == Delivery::Unknown, || {
        format!("{:?} after the request was read", error.delivery())
    })?;
    expect(ONCE, requests(&seen) == 1, || format!("{} requests after a closed connection", requests(&seen)))
}

async fn redirect<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let target = Server::start(vec![], vec![Action::Respond(ok(&answer(), "Connection: close"))]).map_err(set_up)?;
    let location = format!("Location: {}", target.url("/elsewhere"));
    let server = Server::start(vec![], vec![Action::Respond(response(307, &[&location], b""))]).map_err(set_up)?;
    let result = send(make, server.url("/fints")).await;
    let (seen, elsewhere) = (server.finish(), target.finish());
    let error = failure(result, NO_REDIRECT)?;
    let reached = elsewhere.connections.load(Ordering::SeqCst);
    expect(NO_REDIRECT, reached == 0, || format!("{reached} connections to the redirect's target"))?;
    let reported = (error.kind(), error.delivery());
    expect(NO_REDIRECT, reported == (Kind::Status(307), Delivery::Unknown), || format!("{reported:?}"))?;
    expect(ONCE, requests(&seen) == 1, || format!("{} requests", requests(&seen)))
}

async fn server_error<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let page = response(500, &["Content-Type: text/html", "Connection: close"], b"<html>error</html>");
    let server = Server::start(vec![], vec![Action::Respond(page)]).map_err(set_up)?;
    let result = send(make, server.url("/fints")).await;
    let seen = server.finish();
    let error = failure(result, STATUS)?;
    let reported = (error.kind(), error.delivery());
    expect(STATUS, reported == (Kind::Status(500), Delivery::Unknown), || format!("{reported:?}"))?;
    expect(ONCE, requests(&seen) == 1, || format!("{} requests after a 500", requests(&seen)))
}

async fn too_large<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let bound = Endpoint::new(String::new()).max_message_len();
    let flood = vec![b'X'; bound.saturating_add(1)];
    let server = Server::start(vec![], vec![Action::Respond(ok(&flood, "Connection: close"))]).map_err(set_up)?;
    let result = send(make, server.url("/fints")).await;
    drop(server.finish());
    let error = failure(result, BOUNDS)?;
    expect(BOUNDS, error.kind() == Kind::TooLarge, || format!("{:?} for an answer beyond the bound", error.kind()))
}

async fn silence<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let server = Server::start(vec![], vec![Action::Hold(HOLD)]).map_err(set_up)?;
    let result = send(make, server.url("/fints")).await;
    let seen = server.finish();
    let error = failure(result, BOUNDS)?;
    let reported = (error.kind(), error.delivery());
    expect(BOUNDS, reported == (Kind::Timeout, Delivery::Unknown), || format!("{reported:?} from a silent server"))?;
    expect(ONCE, requests(&seen) == 1, || format!("{} requests after a timeout", requests(&seen)))
}

async fn closed_port_is_not_sent<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let url = format!("https://127.0.0.1:{}/fints", closed_port().map_err(set_up)?);
    let error = failure(send(make, url).await, NOT_SENT)?;
    expect(NOT_SENT, error.delivery() == Delivery::NotSent, || {
        format!("{:?} for a refused connection", error.delivery())
    })
}

async fn kept_alive_and_closed<T: client::Transport>(make: &mut impl FnMut(&Endpoint) -> T) -> Result<(), Violation> {
    let first = vec![Action::Respond(ok(&answer(), "Connection: keep-alive")), Action::Close];
    let server = Server::start(vec![first], vec![Action::Close]).map_err(set_up)?;
    let mut transport = make(&Endpoint::new(server.url("/fints")));
    let opened = transport.round_trip(&request()).await;
    let again = transport.round_trip(&request()).await;
    let seen = server.finish();
    opened.map_err(|error| Violation::new(ROUND_TRIP, format!("a kept-alive round trip failed: {error:?}")))?;
    let error = failure(again, NOT_SENT)?;
    expect(NOT_SENT, error.delivery() == Delivery::Unknown, || {
        format!("{:?} after the request was read", error.delivery())
    })?;
    expect(ONCE, requests(&seen) == 2, || format!("{} requests for two round trips", requests(&seen)))
}
