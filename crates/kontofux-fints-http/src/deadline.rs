//! One deadline for a whole round trip, applied to every read and write of
//! the connection.

use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use kontofux_fints::cancel::CancelToken;

use crate::cancel;

/// The moment a round trip must be over.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Deadline {
    /// `None` when the timeout reaches beyond what [`Instant`] can
    /// represent: then there is no deadline in practice.
    at: Option<Instant>,
}

impl Deadline {
    /// The deadline `timeout` from now.
    pub(crate) fn after(timeout: Duration) -> Self {
        Self { at: Instant::now().checked_add(timeout) }
    }

    /// The time left, `Some(None)` without a deadline, `None` when it has
    /// expired.
    pub(crate) fn remaining(self) -> Option<Option<Duration>> {
        match self.at {
            None => Some(None),
            Some(at) => at.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()).map(Some),
        }
    }

    /// The time left as a socket timeout, or the error of an expired
    /// deadline.
    fn socket_timeout(self) -> io::Result<Option<Duration>> {
        self.remaining().ok_or_else(expired)
    }
}

/// The error every expired deadline reads as.
pub(crate) fn expired() -> io::Error {
    io::Error::new(ErrorKind::TimedOut, "the round trip's timeout expired")
}

/// A TCP connection whose every read and write ends by the deadline, or
/// soon after the round trip was cancelled, and which remembers whether it
/// wrote anything since [`Self::forget_writes`].
///
/// The socket timeouts are recomputed before each call, so that a server
/// trickling its answer byte by byte cannot stretch the round trip. An
/// expired socket timeout reads as [`ErrorKind::TimedOut`], never as
/// [`ErrorKind::WouldBlock`], which rustls would take for a non-blocking
/// socket. While the round trip can be cancelled, each wait lasts at most
/// [`cancel::POLL`](crate::cancel::POLL) and is repeated until the
/// deadline, so that a cancellation is noticed in time.
#[derive(Debug)]
pub(crate) struct TimedStream {
    tcp: TcpStream,
    deadline: Deadline,
    cancel: Option<CancelToken>,
    wrote: bool,
}

impl TimedStream {
    pub(crate) fn new(tcp: TcpStream, deadline: Deadline, cancel: Option<CancelToken>) -> Self {
        Self { tcp, deadline, cancel, wrote: false }
    }

    /// Whether a byte was handed to the operating system since the last
    /// [`Self::forget_writes`]: from then on, it may have reached the peer.
    pub(crate) fn wrote(&self) -> bool {
        self.wrote
    }

    /// Starts counting writes anew (after the TLS handshake, so that only
    /// the request counts).
    pub(crate) fn forget_writes(&mut self) {
        self.wrote = false;
    }

    /// The socket timeout of the next wait; the error of a cancelled round
    /// trip or an expired deadline.
    fn next_wait(&self) -> io::Result<Option<Duration>> {
        cancel::check(self.cancel.as_ref())?;
        Ok(cancel::slice(self.deadline.socket_timeout()?, self.cancel.as_ref()))
    }

    /// Whether `error` only ends one slice of a cancellable wait.
    fn slice_ended(&self, error: &io::Error) -> bool {
        self.cancel.is_some() && matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
    }
}

fn timed_out_for_would_block(error: io::Error) -> io::Error {
    if error.kind() == ErrorKind::WouldBlock { expired() } else { error }
}

impl Read for TimedStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            self.tcp.set_read_timeout(self.next_wait()?)?;
            match self.tcp.read(buffer) {
                Err(error) if self.slice_ended(&error) => {}
                read => return read.map_err(timed_out_for_would_block),
            }
        }
    }
}

impl Write for TimedStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        loop {
            self.tcp.set_write_timeout(self.next_wait()?)?;
            match self.tcp.write(buffer) {
                Err(error) if self.slice_ended(&error) => {}
                written => {
                    let written = written.map_err(timed_out_for_would_block)?;
                    self.wrote |= written > 0;
                    return Ok(written);
                }
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_in_the_future_has_time_left() {
        let left = Deadline::after(Duration::from_secs(60)).remaining().unwrap().unwrap();
        assert!(left > Duration::from_secs(50) && left <= Duration::from_secs(60));
    }

    #[test]
    fn a_deadline_of_zero_has_expired() {
        let deadline = Deadline::after(Duration::ZERO);
        assert!(deadline.remaining().is_none());
        assert_eq!(deadline.socket_timeout().unwrap_err().kind(), ErrorKind::TimedOut);
    }

    #[test]
    fn a_timeout_beyond_the_clock_means_no_deadline() {
        assert_eq!(Deadline::after(Duration::MAX).remaining(), Some(None));
    }
}
