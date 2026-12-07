//! Interrupting a blocking call from another thread.
//!
//! A [`CancelToken`] is given to an access (`AccessBuilder::cancel_token`,
//! `Access::set_cancel_token`) and kept by the application, for example by
//! the thread of a "Cancel" button. Cancelling it makes the call that runs
//! on the access return as soon as possible:
//!
//! - **Before a request leaves**, the driver sends nothing: the call fails
//!   with a [`transport::Error`] of
//!   [`Kind::Cancelled`](crate::transport::Kind::Cancelled) and
//!   [`Delivery::NotSent`](crate::transport::Delivery::NotSent), exactly as
//!   a connection that could not be made. An order is then **not**
//!   executed; an answer to a challenge that was not sent hands the
//!   challenge out again.
//! - **While a request is in flight**, a blocking transport that honours
//!   the token ([`blocking::Transport::round_trip_cancellable`](crate::blocking::Transport::round_trip_cancellable),
//!   as `kontofux-fints-http` does) gives up connecting, writing or waiting
//!   for the answer. Once a byte of the request may have reached the bank
//!   the failure is [`Delivery::Unknown`](crate::transport::Delivery::Unknown),
//!   and a request that may execute an order leaves that order **in doubt**
//!   ([`DoubtReason::Interrupted`](crate::outcome::DoubtReason::Interrupted)),
//!   recorded before the request left like every order. Cancelling never
//!   turns an order that may have been executed into one that was not.
//!
//! A token stays cancelled: give the access a new one
//! (`Access::set_cancel_token`) before its next call, for example to end
//! the dialog. The async driver checks the token before every request
//! too; a request in flight there is interrupted by dropping the call's
//! future.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::transport;

/// A flag one thread sets to interrupt the call another thread runs. Clones
/// share the flag.
#[derive(Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    /// A token that is not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancels the token, and with it the call of every access that holds a
    /// clone of it (see the [module documentation](self) for what that
    /// means for an order). Cancelling twice changes nothing.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Whether [`CancelToken::cancel`] was called on this token or a clone.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CancelToken").field("cancelled", &self.is_cancelled()).finish()
    }
}

/// The failure of a request the driver did not send because the call was
/// cancelled.
pub(crate) fn refused() -> transport::Error {
    transport::Error::new(transport::Kind::Cancelled, transport::Delivery::NotSent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clone_sees_the_cancellation() {
        let token = CancelToken::new();
        let held = token.clone();
        assert!(!held.is_cancelled());
        token.cancel();
        token.cancel();
        assert!(held.is_cancelled());
        assert!(!CancelToken::default().is_cancelled(), "a new token is independent");
        assert_eq!(format!("{held:?}"), "CancelToken { cancelled: true }");
    }
}
