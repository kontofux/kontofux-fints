//! Noticing a cancellation while a round trip waits (connecting, the
//! handshake, writing, the answer): every wait is cut into slices of
//! [`POLL`], and the token is looked at between them.

use std::fmt;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use kontofux_fints::cancel::CancelToken;

/// The longest a cancellable wait goes without looking at the token: how
/// late a cancellation may be noticed.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// The cause of every failure of a cancelled round trip. It is not
/// [`io::ErrorKind::Interrupted`], which the standard library's loops
/// retry.
#[derive(Debug, Clone, Copy)]
struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the round trip was cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// The error a cancelled wait reads as.
pub(crate) fn cancelled() -> io::Error {
    io::Error::other(Cancelled)
}

/// Whether `error` is the one of a cancelled wait.
pub(crate) fn is_cancelled(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|cause| cause.is::<Cancelled>())
}

/// Fails with [`cancelled`] once `cancel` is cancelled.
pub(crate) fn check(cancel: Option<&CancelToken>) -> io::Result<()> {
    match cancel {
        Some(token) if token.is_cancelled() => Err(cancelled()),
        _ => Ok(()),
    }
}

/// The longest one wait on a socket may last: `left` of the deadline,
/// and no more than [`POLL`] while the round trip can be cancelled.
pub(crate) fn slice(left: Option<Duration>, cancel: Option<&CancelToken>) -> Option<Duration> {
    match cancel {
        None => left,
        Some(_) => Some(left.map_or(POLL, |left| left.min(POLL))),
    }
}

/// Why [`receive`] returned without a value.
#[derive(Debug)]
pub(crate) enum Waited {
    /// `limit` passed first.
    Timeout,
    /// The sender is gone without a value.
    Disconnected,
    /// The round trip was cancelled.
    Cancelled,
}

/// Receives from `receiver` within `limit` (`None`: no limit), noticing a
/// cancellation within [`POLL`].
pub(crate) fn receive<T>(
    receiver: &Receiver<T>,
    limit: Option<Duration>,
    cancel: Option<&CancelToken>,
) -> Result<T, Waited> {
    let until = limit.and_then(|limit| Instant::now().checked_add(limit));
    loop {
        if check(cancel).is_err() {
            return Err(Waited::Cancelled);
        }
        let left = until.map(|until| until.saturating_duration_since(Instant::now()));
        let wait = slice(left, cancel).unwrap_or(Duration::MAX);
        match receiver.recv_timeout(wait) {
            Ok(value) => return Ok(value),
            Err(RecvTimeoutError::Disconnected) => return Err(Waited::Disconnected),
            Err(RecvTimeoutError::Timeout) if left.is_some_and(|left| left <= wait) => return Err(Waited::Timeout),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    #[test]
    fn a_cancelled_wait_is_recognised() {
        assert!(is_cancelled(&cancelled()));
        assert!(!is_cancelled(&io::Error::other("other")));
        assert!(!is_cancelled(&io::ErrorKind::TimedOut.into()));
        let token = CancelToken::new();
        assert!(check(Some(&token)).is_ok() && check(None).is_ok());
        token.cancel();
        assert!(is_cancelled(&check(Some(&token)).unwrap_err()));
    }

    #[test]
    fn a_wait_is_sliced_only_while_it_can_be_cancelled() {
        let token = CancelToken::new();
        assert_eq!(slice(None, None), None);
        assert_eq!(slice(Some(Duration::from_secs(9)), None), Some(Duration::from_secs(9)));
        assert_eq!(slice(None, Some(&token)), Some(POLL));
        assert_eq!(slice(Some(Duration::from_secs(9)), Some(&token)), Some(POLL));
        assert_eq!(slice(Some(Duration::from_millis(1)), Some(&token)), Some(Duration::from_millis(1)));
    }

    #[test]
    fn receiving_ends_with_the_value_the_limit_or_the_cancellation() {
        let (sender, receiver) = mpsc::channel();
        sender.send(7).unwrap();
        assert_eq!(receive(&receiver, None, None).unwrap(), 7);
        assert!(matches!(receive(&receiver, Some(Duration::from_millis(120)), None), Err(Waited::Timeout)));
        let token = CancelToken::new();
        let canceller = token.clone();
        let cancelling = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            canceller.cancel();
        });
        assert!(matches!(receive(&receiver, None, Some(&token)), Err(Waited::Cancelled)));
        cancelling.join().unwrap();
        drop(sender);
        assert!(matches!(receive(&receiver, None, None), Err(Waited::Disconnected)));
    }
}
