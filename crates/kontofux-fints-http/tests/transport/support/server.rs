//! A bank stand-in on 127.0.0.1 in the test process: a TLS server (or a
//! plain TCP one, for the failures) that serves a fixed number of
//! connections on a thread of its own and records what it received.
//!
//! It never waits forever: accepting gives up after [`ACCEPT_WINDOW`], and
//! every socket has read and write timeouts, so a test whose client never
//! connects still ends.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustls::{ProtocolVersion, ServerConfig, ServerConnection, StreamOwned};

/// How long a server waits for each expected connection.
pub const ACCEPT_WINDOW: Duration = Duration::from_secs(10);

/// The bound of a request head the server reads.
const MAX_HEAD: usize = 64 * 1024;

/// What the server does with one connection after it read the request.
#[derive(Clone)]
pub enum Answer {
    /// Writes these bytes, ends TLS cleanly and closes.
    Send(Vec<u8>),
    /// Writes these bytes, then keeps the connection open this long.
    SendAndHold(Vec<u8>, Duration),
    /// Writes these bytes one at a time with this pause between them.
    Dribble(Vec<u8>, Duration),
    /// Writes these bytes and closes the connection without TLS'
    /// `close_notify`, as some bank front ends do.
    SendAndDrop(Vec<u8>),
    /// Ends TLS cleanly and closes without answering.
    Close,
}

/// A request as the server received it.
#[derive(Debug, Clone)]
pub struct Request {
    /// The request line, e.g. `POST /pintan HTTP/1.1`.
    pub line: String,
    /// The header fields in order, names as sent.
    pub headers: Vec<(String, String)>,
    /// The body, as long as `Content-Length` said.
    pub body: Vec<u8>,
}

impl Request {
    /// The value of the header `name` (case-insensitive), if sent once or
    /// more: the first one.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// The header names, lower case, sorted.
    pub fn header_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.headers.iter().map(|(name, _)| name.to_ascii_lowercase()).collect();
        names.sort();
        names
    }
}

/// What the server saw on one connection.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// The request, if one arrived completely.
    pub request: Option<Request>,
    /// The negotiated TLS version, if the handshake completed.
    pub tls_version: Option<ProtocolVersion>,
    /// The server name the client asked for (SNI).
    pub server_name: Option<String>,
    /// For a plain TCP server: every byte it received.
    pub raw: Vec<u8>,
}

/// A running server. [`Server::finish`] waits for it and returns what it saw.
pub struct Server {
    address: SocketAddr,
    worker: JoinHandle<Vec<Seen>>,
    stop: Arc<AtomicBool>,
}

/// The listening socket of a server, and the signal to stop accepting.
struct Listener {
    tcp: TcpListener,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// A TLS server that serves one connection per answer, in order.
    pub fn tls(config: Arc<ServerConfig>, answers: Vec<Answer>) -> Self {
        Self::spawn(move |listener| {
            let mut seen = Vec::new();
            for answer in answers {
                let Some(tcp) = listener.accept() else { break };
                seen.push(serve_tls(tcp, Arc::clone(&config), answer));
            }
            seen
        })
    }

    /// A TLS server that answers one request with `answer`.
    pub fn answering(config: Arc<ServerConfig>, answer: Vec<u8>) -> Self {
        Self::tls(config, vec![Answer::Send(answer)])
    }

    /// A TCP server that accepts one connection and says nothing for
    /// `hold`: a TLS handshake never completes.
    pub fn silent(hold: Duration) -> Self {
        Self::spawn(move |listener| {
            let Some(mut tcp) = listener.accept() else { return Vec::new() };
            vec![Seen { raw: read_for(&mut tcp, hold), ..Seen::default() }]
        })
    }

    /// A TCP server without TLS that reads what arrives for a moment and
    /// answers with `answer` in plain text.
    pub fn plain(answer: Vec<u8>) -> Self {
        Self::spawn(move |listener| {
            let Some(mut tcp) = listener.accept() else { return Vec::new() };
            let raw = read_for(&mut tcp, Duration::from_millis(500));
            let _ = tcp.write_all(&answer);
            vec![Seen { raw, ..Seen::default() }]
        })
    }

    fn spawn(serve: impl FnOnce(Listener) -> Vec<Seen> + Send + 'static) -> Self {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = tcp.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let listener = Listener { tcp, stop: Arc::clone(&stop) };
        Self { address, worker: thread::spawn(move || serve(listener)), stop }
    }

    /// The server's port.
    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// `https://127.0.0.1:<port><path>`.
    pub fn url(&self, path: &str) -> String {
        format!("https://127.0.0.1:{}{path}", self.port())
    }

    /// Waits for the server to finish and returns what it saw on each
    /// connection it accepted.
    pub fn finish(self) -> Vec<Seen> {
        self.worker.join().unwrap()
    }

    /// Stops accepting at once and returns what the server saw: for a
    /// server that is expected to see nobody, without waiting for
    /// [`ACCEPT_WINDOW`] to pass.
    pub fn finish_now(self) -> Vec<Seen> {
        self.stop.store(true, Ordering::SeqCst);
        self.finish()
    }

    /// The one request the server received.
    pub fn request(self) -> Request {
        let seen = self.finish();
        assert_eq!(seen.len(), 1, "one connection");
        seen.into_iter().next().unwrap().request.expect("a complete request")
    }
}

/// An address on which nothing listens: a port that was just free.
pub fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

impl Listener {
    /// The next connection, unless [`ACCEPT_WINDOW`] passes or the server
    /// is told to stop first.
    fn accept(&self) -> Option<TcpStream> {
        self.tcp.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + ACCEPT_WINDOW;
        while Instant::now() < deadline && !self.stop.load(Ordering::SeqCst) {
            match self.tcp.accept() {
                Ok((tcp, _)) => {
                    tcp.set_nonblocking(false).unwrap();
                    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
                    return Some(tcp);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
                Err(_) => return None,
            }
        }
        None
    }
}

fn serve_tls(tcp: TcpStream, config: Arc<ServerConfig>, answer: Answer) -> Seen {
    let mut tls = StreamOwned::new(ServerConnection::new(config).unwrap(), tcp);
    let request = read_request(&mut tls);
    let seen = Seen {
        tls_version: tls.conn.protocol_version(),
        server_name: tls.conn.server_name().map(str::to_owned),
        request,
        raw: Vec::new(),
    };
    if seen.request.is_some() {
        respond(&mut tls, answer);
    }
    seen
}

fn respond(tls: &mut StreamOwned<ServerConnection, TcpStream>, answer: Answer) {
    // The client may give up early; a failed write is part of the test.
    match answer {
        Answer::Send(bytes) => {
            let _ = tls.write_all(&bytes);
            close(tls);
        }
        Answer::SendAndHold(bytes, hold) => {
            let _ = tls.write_all(&bytes).and_then(|()| tls.flush());
            thread::sleep(hold);
        }
        Answer::Dribble(bytes, pause) => {
            for byte in bytes {
                if tls.write_all(&[byte]).and_then(|()| tls.flush()).is_err() {
                    return;
                }
                thread::sleep(pause);
            }
            close(tls);
        }
        Answer::SendAndDrop(bytes) => {
            let _ = tls.write_all(&bytes).and_then(|()| tls.flush());
            let _ = tls.sock.shutdown(std::net::Shutdown::Both);
        }
        Answer::Close => close(tls),
    }
}

fn close(tls: &mut StreamOwned<ServerConnection, TcpStream>) {
    tls.conn.send_close_notify();
    let _ = tls.flush();
}

/// Reads a request head and its body; `None` if the handshake fails or the
/// request is incomplete.
fn read_request(stream: &mut impl Read) -> Option<Request> {
    let mut head = Vec::new();
    let mut byte = [0; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > MAX_HEAD || stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).ok()?;
    let mut lines = head.trim_end().split("\r\n");
    let line = lines.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
        .collect();
    let mut request = Request { line, headers, body: Vec::new() };
    let length: usize = request.header("content-length").map_or(Some(0), |value| value.parse().ok())?;
    request.body = vec![0; length];
    stream.read_exact(&mut request.body).ok()?;
    Some(request)
}

fn read_for(tcp: &mut TcpStream, duration: Duration) -> Vec<u8> {
    let deadline = Instant::now() + duration;
    let mut received = Vec::new();
    let mut buffer = [0; 4096];
    while let Some(left) = deadline.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
        tcp.set_read_timeout(Some(left)).unwrap();
        match tcp.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => received.extend_from_slice(&buffer[..read]),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    received
}
