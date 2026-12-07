//! Connecting to one of several addresses of a host: the address families
//! alternate, and a new attempt starts whenever the one before has not
//! succeeded within a short delay, without giving up on it (the "Happy
//! Eyeballs" of RFC 8305, §4 and §5). A dead IPv6 route then costs the
//! delay, not the whole connect timeout, and the first connection made
//! wins.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kontofux_fints::cancel::CancelToken;

use crate::cancel::{self, Waited};

/// The delay before the next attempt starts (RFC 8305 §5 recommends
/// 250 ms).
pub(super) const ATTEMPT_DELAY: Duration = Duration::from_millis(250);

/// The order to try `addresses` in: the family of the first one first,
/// then the families alternating, each family in the order given
/// (RFC 8305 §4).
pub(super) fn interleave(addresses: &[SocketAddr]) -> Vec<SocketAddr> {
    let first_v6 = addresses.first().is_some_and(SocketAddr::is_ipv6);
    let (preferred, other): (Vec<SocketAddr>, Vec<SocketAddr>) =
        addresses.iter().partition(|address| address.is_ipv6() == first_v6);
    let mut ordered = Vec::with_capacity(addresses.len());
    let (mut preferred, mut other) = (preferred.into_iter(), other.into_iter());
    loop {
        match (preferred.next(), other.next()) {
            (None, None) => return ordered,
            (first, second) => ordered.extend(first.into_iter().chain(second)),
        }
    }
}

/// Runs `attempt` for the `addresses` in order, the next one `delay`
/// after the one before or as soon as it failed, and returns the first
/// success, or the last failure once every attempt failed.
///
/// Each attempt runs on a thread of its own and must end by itself (a
/// connect timeout). An attempt that succeeds after another one won, or
/// after the round trip was cancelled ([`cancel::cancelled`]), is dropped
/// on its thread: the connection is closed.
pub(super) fn race<T, A>(
    addresses: Vec<SocketAddr>,
    delay: Duration,
    cancel: Option<&CancelToken>,
    attempt: A,
) -> io::Result<T>
where
    T: Send + 'static,
    A: Fn(SocketAddr) -> io::Result<T> + Send + Sync + 'static,
{
    let attempt = Arc::new(attempt);
    let (sender, results) = mpsc::channel();
    let mut queued = addresses.into_iter();
    let mut running = 0usize;
    let mut last = io::Error::new(io::ErrorKind::NotFound, "the host has no address");
    loop {
        if running == 0 || queued.len() > 0 {
            match queued.next() {
                Some(address) => {
                    start(address, &attempt, &sender)?;
                    // At most one per address: exact.
                    running = running.saturating_add(1);
                }
                None => return Err(last),
            }
        }
        // While addresses are left, wait `delay` for an outcome; then for as
        // long as the running attempts take, each bounded by its own
        // timeout. (This thread keeps a sender, so the channel cannot
        // disconnect.)
        let limit = (queued.len() > 0).then_some(delay);
        let outcome = match cancel::receive(&results, limit, cancel) {
            Ok(outcome) => outcome,
            Err(Waited::Timeout) => continue,
            Err(Waited::Disconnected) => return Err(last),
            Err(Waited::Cancelled) => return Err(cancel::cancelled()),
        };
        match outcome {
            Ok(connection) => return Ok(connection),
            Err(error) => {
                running = running.saturating_sub(1);
                last = error;
            }
        }
    }
}

/// Starts `attempt` for `address` on a thread that sends its outcome.
fn start<T, A>(address: SocketAddr, attempt: &Arc<A>, sender: &mpsc::Sender<io::Result<T>>) -> io::Result<()>
where
    T: Send + 'static,
    A: Fn(SocketAddr) -> io::Result<T> + Send + Sync + 'static,
{
    let (attempt, sender) = (Arc::clone(attempt), sender.clone());
    thread::Builder::new().name("kontofux-fints-http-connect".to_owned()).spawn(move || {
        // Nobody listens any more once another attempt won: the
        // connection is dropped here.
        let _ = sender.send(attempt(address));
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn v4(last: u8) -> SocketAddr {
        SocketAddr::from(([192, 0, 2, last], 443))
    }

    fn v6(last: u16) -> SocketAddr {
        SocketAddr::from(([0x2001, 0xdb8, 0, 0, 0, 0, 0, last], 443))
    }

    #[test]
    fn the_families_alternate_starting_with_the_first_address() {
        assert_eq!(interleave(&[v6(1), v6(2), v6(3), v4(1)]), [v6(1), v4(1), v6(2), v6(3)]);
        assert_eq!(interleave(&[v4(1), v4(2), v6(1), v6(2)]), [v4(1), v6(1), v4(2), v6(2)]);
        assert_eq!(interleave(&[v4(1)]), [v4(1)]);
        assert!(interleave(&[]).is_empty());
    }

    #[test]
    fn an_attempt_that_hangs_costs_only_the_delay() {
        let started = Instant::now();
        let winner = race(vec![v6(1), v4(1)], Duration::from_millis(20), None, |address| {
            if address.is_ipv6() {
                thread::sleep(Duration::from_secs(3));
                Err(io::ErrorKind::TimedOut.into())
            } else {
                Ok(address)
            }
        });
        assert_eq!(winner.unwrap(), v4(1));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn a_failed_attempt_starts_the_next_one_at_once() {
        let started = Instant::now();
        let winner = race(vec![v4(1), v4(2)], Duration::from_secs(5), None, |address| {
            if address == v4(1) { Err(io::ErrorKind::ConnectionRefused.into()) } else { Ok(address) }
        });
        assert_eq!(winner.unwrap(), v4(2));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn when_every_attempt_fails_the_last_failure_is_reported() {
        let failed = race(vec![v4(1), v4(2)], Duration::from_millis(1), None, |address| -> io::Result<()> {
            thread::sleep(Duration::from_millis(if address == v4(1) { 100 } else { 10 }));
            Err(io::Error::new(io::ErrorKind::ConnectionRefused, address.to_string()))
        });
        assert_eq!(failed.unwrap_err().to_string(), v4(1).to_string());
        let none = race(Vec::new(), ATTEMPT_DELAY, None, |_| -> io::Result<()> { Ok(()) });
        assert_eq!(none.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_cancellation_ends_the_wait_for_the_attempts() {
        let token = CancelToken::new();
        token.cancel();
        let started = Instant::now();
        let cancelled = race(vec![v4(1)], ATTEMPT_DELAY, Some(&token), |_| -> io::Result<()> {
            thread::sleep(Duration::from_secs(3));
            Ok(())
        });
        assert!(cancel::is_cancelled(&cancelled.unwrap_err()));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }
}
