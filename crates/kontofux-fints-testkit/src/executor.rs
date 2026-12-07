//! The smallest executor that runs the async driver: no runtime, no thread.
//!
//! The async API of `kontofux-fints` needs no particular runtime
//! (`../kontofux-fints/docs/ARCHITECTURE.md` §12.1). Every transport and store
//! of this crate completes its futures at once, so a busy loop over
//! [`Future::poll`] with a no-op waker is enough, and tests show that nothing
//! in the driver depends on a runtime.

use std::future::Future;
use std::task::{Context, Poll, Waker};

/// Runs `future` to completion on the calling thread.
///
/// Meant for futures that are ready without outside events, as all futures
/// of this crate's transports and stores are. A future that waits for a
/// wake-up from elsewhere (a timer, a socket) would spin forever: use a real
/// executor for those.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_a_future_that_is_ready_after_several_polls() {
        struct Countdown(u8);
        impl Future for Countdown {
            type Output = &'static str;
            fn poll(mut self: std::pin::Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
                if self.0 == 0 {
                    return Poll::Ready("done");
                }
                self.0 -= 1;
                Poll::Pending
            }
        }
        assert_eq!(block_on(Countdown(3)), "done");
    }
}
