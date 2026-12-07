//! Resolving the bank's host name within the round trip's time.

use std::io;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kontofux_fints::cancel::CancelToken;

use crate::address::{Address, Host};
use crate::cancel::{self, Waited};

/// The addresses of `address`, resolved by the operating system within
/// `limit`.
///
/// The resolver cannot be interrupted, so it runs on a thread of its own;
/// when `limit` passes first, the round trip fails with
/// [`io::ErrorKind::TimedOut`] (on a cancellation with
/// [`cancel::cancelled`]) and the thread ends with the resolver's own
/// timeout, its result unused.
pub(super) fn resolve(address: &Address, limit: Duration, cancel: Option<&CancelToken>) -> io::Result<Vec<SocketAddr>> {
    let name = match &address.host {
        Host::Ip(ip) => return Ok(vec![SocketAddr::new(*ip, address.port)]),
        Host::Name(name) => name.clone(),
    };
    let port = address.port;
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::Builder::new().name("kontofux-fints-http-resolve".to_owned()).spawn(move || {
        let resolved = (name.as_str(), port).to_socket_addrs().map(Iterator::collect::<Vec<_>>);
        // Nobody listens any more if the limit passed.
        let _ = sender.send(resolved);
    })?;
    let resolved = cancel::receive(&receiver, Some(limit), cancel).map_err(|waited| match waited {
        Waited::Timeout => io::Error::new(io::ErrorKind::TimedOut, "the host name was not resolved in time"),
        Waited::Disconnected => io::Error::other("the resolver ended without a result"),
        Waited::Cancelled => cancel::cancelled(),
    })??;
    if resolved.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the host has no address"));
    }
    Ok(resolved)
}
