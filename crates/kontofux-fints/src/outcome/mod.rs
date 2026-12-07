//! What happened to an order: one rule and one function answer it,
//! independent of what became of the dialog (docs/API.md §4.1).
//!
//! | Result of an order call | [`OrderOutcome`] | Meaning |
//! |---|---|---|
//! | `Ok(Step::Done(_))` | [`OrderOutcome::Accepted`] | the bank accepted it |
//! | `Ok(Step::Challenge(_))` | [`OrderOutcome::AwaitingUser`] | not executed; nothing is lost while the challenge is kept |
//! | `Err(e)`, [`Error::order_fate`] is [`OrderFate::NotExecuted`] | [`OrderOutcome::NotExecuted`] | declined or never sent; safe to change and submit again |
//! | `Err(Error::InDoubt(_))` | [`OrderOutcome::InDoubt`] | may or may not have been executed; never resubmit automatically |
//!
//! Every error after an order may have left the machine that does not
//! settle it definitely is [`Error::InDoubt`], with the cause inside; no
//! other variant means "in doubt". The engine enforces this in the one place
//! that settles a request.

mod damaged;
mod doubt;
mod intent;
mod unsettled;

use crate::dialog::Operation;
use crate::error::Error;
use crate::sca::Step;

pub use self::damaged::DamagedChallenge;
pub use self::doubt::{DoubtReason, InDoubt};
pub use self::intent::{Intent, IntentId};
pub use self::unsettled::Unsettled;
pub use crate::dialog::{OrderIntent, OrderStage};

/// What an error says about an order: complete by definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderFate {
    /// The order was not executed: declined, or never sent. It is safe to
    /// change it and submit it again.
    NotExecuted,
    /// The order may or may not have been executed. Never submit it again
    /// automatically; let the user check the account.
    InDoubt,
    /// The order was executed; the error is about what came after it. Only
    /// the convenience layer's `PinChanged` says so: the bank confirmed a
    /// PIN change whose new PIN it can no longer hand back, so the PIN given
    /// to the change is the user's PIN from now on.
    Executed,
}

/// What became of an order call: complete by definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderOutcome {
    /// The bank accepted the order.
    Accepted,
    /// The bank waits for the user (a TAN, an approval, a payee decision);
    /// the order is not executed yet.
    AwaitingUser,
    /// The order was not executed.
    NotExecuted,
    /// The order may or may not have been executed.
    InDoubt,
}

/// The outcome of an order call from its result (docs/API.md §4.1).
pub fn order_outcome<D, O: Operation>(result: &Result<Step<D, O>, Error>) -> OrderOutcome {
    match result {
        Ok(Step::Done(_)) => OrderOutcome::Accepted,
        Ok(Step::Challenge(_)) => OrderOutcome::AwaitingUser,
        Err(error) => match error.order_fate() {
            OrderFate::NotExecuted => OrderOutcome::NotExecuted,
            OrderFate::InDoubt => OrderOutcome::InDoubt,
            OrderFate::Executed => OrderOutcome::Accepted,
        },
    }
}
