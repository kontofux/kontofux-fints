//! Opening the connection of one round trip: resolving the host, connecting
//! to one of its addresses and completing the TLS handshake. Nothing of the
//! request is sent here, so every failure is `Delivery::NotSent`.

mod race;
mod resolve;

use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use kontofux_fints::cancel::CancelToken;
use rustls::{ClientConfig, ClientConnection, StreamOwned};

use crate::address::Address;
use crate::deadline::{Deadline, TimedStream, expired};
use crate::error::Failure;

/// A connection with its handshake done.
pub(crate) type Stream = StreamOwned<ClientConnection, TimedStream>;

/// Resolves and connects to `address` and completes the TLS handshake:
/// resolving within `connect_timeout`, each connection attempt within
/// `connect_timeout`, everything within the `deadline`, each step given up
/// soon after `cancel` is cancelled.
///
/// The returned stream has written nothing since the handshake
/// ([`TimedStream::wrote`]).
pub(crate) fn open(
    address: &Address,
    config: &Arc<ClientConfig>,
    connect_timeout: Duration,
    deadline: Deadline,
    cancel: Option<&CancelToken>,
) -> Result<Stream, Failure> {
    let resolved = limit(connect_timeout, deadline)
        .and_then(|limit| resolve::resolve(address, limit, cancel))
        .map_err(Failure::connect)?;
    let tcp = connect(&resolved, connect_timeout, deadline, cancel)?;
    let connection = ClientConnection::new(Arc::clone(config), address.server_name.clone()).map_err(Failure::tls)?;
    let mut stream = StreamOwned::new(connection, TimedStream::new(tcp, deadline, cancel.cloned()));
    handshake(&mut stream)?;
    stream.sock.forget_writes();
    Ok(stream)
}

/// The time a step of connecting may take: `connect_timeout`, or what is
/// left of the `deadline` if that is less.
fn limit(connect_timeout: Duration, deadline: Deadline) -> io::Result<Duration> {
    match deadline.remaining() {
        None => Err(expired()),
        Some(None) => Ok(connect_timeout),
        Some(Some(left)) => Ok(connect_timeout.min(left)),
    }
}

/// Connects to one of `addresses` (several, or while the round trip can be
/// cancelled: [`race::race`], which can stop waiting); the last failure is
/// the one reported.
fn connect(
    addresses: &[SocketAddr],
    connect_timeout: Duration,
    deadline: Deadline,
    cancel: Option<&CancelToken>,
) -> Result<TcpStream, Failure> {
    let attempt = move |address: SocketAddr| {
        let tcp = TcpStream::connect_timeout(&address, limit(connect_timeout, deadline)?)?;
        tcp.set_nodelay(true)?;
        Ok(tcp)
    };
    match (addresses, cancel) {
        ([address], None) => attempt(*address),
        _ => race::race(race::interleave(addresses), race::ATTEMPT_DELAY, cancel, attempt),
    }
    .map_err(Failure::connect)
}

/// Drives the handshake to its end, including the client's last flight.
fn handshake(stream: &mut Stream) -> Result<(), Failure> {
    while stream.conn.is_handshaking() {
        let (read, written) = stream.conn.complete_io(&mut stream.sock).map_err(Failure::handshake)?;
        if read == 0 && written == 0 && stream.conn.is_handshaking() {
            return Err(Failure::handshake(io::ErrorKind::UnexpectedEof.into()));
        }
    }
    while stream.conn.wants_write() {
        if stream.conn.write_tls(&mut stream.sock).map_err(Failure::handshake)? == 0 {
            return Err(Failure::handshake(io::ErrorKind::WriteZero.into()));
        }
    }
    Ok(())
}
