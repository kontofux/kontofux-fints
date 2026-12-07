//! A bank's web server stand-in on 127.0.0.1: TLS with the fixed test
//! certificate, one thread per connection, each connection served by a
//! script, and a count of every request that arrived.
//!
//! It never waits forever: accepting stops when the server is stopped or
//! after [`ACCEPT_WINDOW`], every socket has read and write timeouts, and a
//! held connection checks the stop signal.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

/// The root of the test PKI, DER: what the transport under test trusts.
pub(super) const ROOT: &[u8] = include_bytes!("pki/ca.der");
const CERTIFICATE: &[u8] = include_bytes!("pki/server.der");
const KEY: &[u8] = include_bytes!("pki/server.key.der");

/// The longest a server accepts connections.
const ACCEPT_WINDOW: Duration = Duration::from_secs(30);
/// The read and write timeouts of a connection.
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);
/// The bound of a request head and of a request body.
const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 16 * 1024 * 1024;

/// What the server does with one request on a connection.
#[derive(Debug, Clone)]
pub(super) enum Action {
    /// Writes these bytes; the connection stays open for the next action,
    /// or is closed cleanly after the last one.
    Respond(Vec<u8>),
    /// Closes the connection without answering.
    Close,
    /// Keeps the connection open without answering until the server stops
    /// or this long passed.
    Hold(Duration),
}

/// What the server saw.
#[derive(Debug, Default)]
pub(super) struct Seen {
    /// Every connection accepted.
    pub(super) connections: AtomicUsize,
    /// Every complete request read.
    pub(super) requests: AtomicUsize,
    /// The body of the first request.
    pub(super) first_body: Mutex<Option<Vec<u8>>>,
    /// The request line of the first request.
    pub(super) first_line: Mutex<Option<String>>,
}

/// A running server.
pub(super) struct Server {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    seen: Arc<Seen>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    /// Serves the `n`-th connection with `scripts[n]`, and every one beyond
    /// them with `beyond`.
    pub(super) fn start(scripts: Vec<Vec<Action>>, beyond: Vec<Action>) -> Result<Self, String> {
        let config = config()?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        let (stop, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(Seen::default()));
        let context = Context { config, stop: Arc::clone(&stop), seen: Arc::clone(&seen) };
        let worker = thread::spawn(move || accept(&listener, &context, scripts, &beyond));
        Ok(Self { address, stop, seen, worker: Some(worker) })
    }

    /// `https://127.0.0.1:<port><path>`.
    pub(super) fn url(&self, path: &str) -> String {
        format!("https://127.0.0.1:{}{path}", self.address.port())
    }

    /// Stops the server and waits for every connection to end; returns what
    /// it saw.
    pub(super) fn finish(mut self) -> Arc<Seen> {
        self.shut_down();
        Arc::clone(&self.seen)
    }

    fn shut_down(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            // A panicking server thread has seen what it saw; nothing to add.
            let _ = worker.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// A port on which nothing listens: one that was just free.
pub(super) fn closed_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    listener.local_addr().map(|address| address.port()).map_err(|error| error.to_string())
}

/// What every connection thread shares.
#[derive(Clone)]
struct Context {
    config: Arc<ServerConfig>,
    stop: Arc<AtomicBool>,
    seen: Arc<Seen>,
}

fn config() -> Result<Arc<ServerConfig>, String> {
    let chain = vec![CertificateDer::from(CERTIFICATE), CertificateDer::from(ROOT)];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY));
    let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_no_client_auth().with_single_cert(chain, key))
        .map_err(|error| error.to_string())?;
    Ok(Arc::new(config))
}

fn accept(listener: &TcpListener, context: &Context, scripts: Vec<Vec<Action>>, beyond: &[Action]) {
    let deadline = Instant::now() + ACCEPT_WINDOW;
    let mut scripts = scripts.into_iter();
    let mut connections = Vec::new();
    while Instant::now() < deadline && !context.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((tcp, _)) => {
                context.seen.connections.fetch_add(1, Ordering::SeqCst);
                let script = scripts.next().unwrap_or_else(|| beyond.to_vec());
                let context = context.clone();
                connections.push(thread::spawn(move || serve(tcp, &context, script)));
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(2)),
            Err(_) => break,
        }
    }
    for connection in connections {
        let _ = connection.join();
    }
}

fn serve(tcp: TcpStream, context: &Context, script: Vec<Action>) {
    let ready = tcp.set_nonblocking(false).and_then(|()| {
        tcp.set_read_timeout(Some(SOCKET_TIMEOUT))?;
        tcp.set_write_timeout(Some(SOCKET_TIMEOUT))
    });
    let Ok(connection) = ServerConnection::new(Arc::clone(&context.config)) else { return };
    if ready.is_err() {
        return;
    }
    let mut tls = StreamOwned::new(connection, tcp);
    let mut buffer = Vec::new();
    for action in script {
        let Some(request) = read_request(&mut tls, &mut buffer) else { return };
        let last = request.close;
        note(&context.seen, request.line, request.body);
        match action {
            Action::Respond(bytes) => {
                if tls.write_all(&bytes).and_then(|()| tls.flush()).is_err() {
                    return;
                }
                // The client asked to close after this answer.
                if last {
                    break;
                }
            }
            Action::Close => break,
            Action::Hold(hold) => {
                let until = Instant::now() + hold;
                while Instant::now() < until && !context.stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(10));
                }
                break;
            }
        }
    }
    tls.conn.send_close_notify();
    let _ = tls.flush();
}

/// Counts a request and keeps the first one.
fn note(seen: &Seen, line: String, body: Vec<u8>) {
    if seen.requests.fetch_add(1, Ordering::SeqCst) == 0 {
        *seen.first_line.lock().unwrap_or_else(PoisonError::into_inner) = Some(line);
        *seen.first_body.lock().unwrap_or_else(PoisonError::into_inner) = Some(body);
    }
}

/// A request as the server read it.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    /// The request line.
    line: String,
    /// The body, as long as `Content-Length` said.
    body: Vec<u8>,
    /// The client sent `Connection: close`.
    close: bool,
}

/// The next request on a connection. `None` when the connection ends first
/// or the request is not one. `buffer` keeps what arrived beyond it.
fn read_request(stream: &mut impl Read, buffer: &mut Vec<u8>) -> Option<Request> {
    let head_end = loop {
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
        if buffer.len() > MAX_HEAD {
            return None;
        }
        fill(stream, buffer)?;
    };
    let head = String::from_utf8_lossy(buffer.get(..head_end)?).into_owned();
    let line = head.lines().next()?.to_owned();
    let length = header(&head, "content-length")?.parse().ok().filter(|length| *length <= MAX_BODY)?;
    let close = header(&head, "connection").is_some_and(|value| value.eq_ignore_ascii_case("close"));
    let body_start = head_end.checked_add(4)?;
    let body_end = body_start.checked_add(length)?;
    while buffer.len() < body_end {
        fill(stream, buffer)?;
    }
    let body = buffer.get(body_start..body_end)?.to_vec();
    buffer.drain(..body_end);
    Some(Request { line, body, close })
}

/// The value of the header field `name` (lower case), if sent.
fn header(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (field, value) = line.split_once(':')?;
        field.trim().eq_ignore_ascii_case(name).then(|| value.trim().to_owned())
    })
}

fn fill(stream: &mut impl Read, buffer: &mut Vec<u8>) -> Option<()> {
    let mut chunk = [0; 16 * 1024];
    let read = stream.read(&mut chunk).ok().filter(|read| *read > 0)?;
    buffer.extend_from_slice(chunk.get(..read)?);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_read_one_after_the_other() {
        let mut buffer = Vec::new();
        let mut wire: &[u8] =
            b"POST /a HTTP/1.1\r\nContent-Length: 3\r\n\r\nabcPOST /b HTTP/1.1\r\ncontent-length:1\r\nConnection: Close\r\n\r\nd";
        let first = Request { line: "POST /a HTTP/1.1".to_owned(), body: b"abc".to_vec(), close: false };
        let second = Request { line: "POST /b HTTP/1.1".to_owned(), body: b"d".to_vec(), close: true };
        assert_eq!(read_request(&mut wire, &mut buffer), Some(first));
        assert_eq!(read_request(&mut wire, &mut buffer), Some(second));
        assert_eq!(read_request(&mut wire, &mut buffer), None);
    }

    #[test]
    fn a_request_without_length_or_cut_short_is_none() {
        let mut wire: &[u8] = b"POST / HTTP/1.1\r\n\r\n";
        assert_eq!(read_request(&mut wire, &mut Vec::new()), None);
        let mut wire: &[u8] = b"POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nab";
        assert_eq!(read_request(&mut wire, &mut Vec::new()), None);
    }

    #[test]
    fn the_test_pki_makes_a_server_configuration() {
        assert!(config().is_ok());
    }
}
