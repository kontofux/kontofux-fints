//! The intents a driver records: requests that may execute an order,
//! recorded before they are sent.

use super::DoubtReason;
use crate::dialog::OrderIntent;
use crate::types::{OrderRef, Timestamp};

pub use crate::types::IntentId;

/// The record of a request that may execute an order, written to the store
/// before the request was sent.
///
/// An application meets it in two lists of its access:
///
/// - `Access::orders_in_doubt`: the outcome is not known. The order
///   **may or may not have been executed**: the answer was lost, could not
///   be read, or the process ended before the outcome was stored. Let the
///   user check the account, then remove it with `Access::resolve`. Never
///   send the order again on the strength of an intent alone.
/// - `Access::accepted_orders`: the bank accepted the order. It stays
///   listed until the application says it has taken note
///   (`Access::acknowledge`), so that a crash between the bank's answer and
///   the application's own bookkeeping does not lose the fact.
///
/// An order that was declined, cancelled or never sent is in neither list.
/// [`Intent::reference`] says which of the application's orders it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intent {
    pub(crate) id: IntentId,
    pub(crate) order: OrderIntent,
    pub(crate) recorded: Timestamp,
    /// Why the order is in doubt; `None` once the bank accepted it.
    pub(crate) doubt: Option<DoubtReason>,
}

impl Intent {
    /// Identifies the intent for `Access::resolve`.
    pub fn id(&self) -> IntentId {
        self.id
    }

    /// What the request was: the kind of operation, which message of the
    /// order, the dialog and the message number.
    pub fn order(&self) -> &OrderIntent {
        &self.order
    }

    /// When the intent was recorded, by the clock of the access: UTC
    /// (the [`Clock`](crate::env::Clock) contract), and `1970-01-01` if the
    /// system clock was unusable. Convert it before showing it to the user.
    pub fn recorded_at(&self) -> Timestamp {
        self.recorded
    }

    /// Why the order is in doubt, for an entry of `Access::orders_in_doubt`:
    /// [`DoubtReason::Interrupted`] until an answer said more, also after a
    /// crash. `None` for an accepted order.
    pub fn doubt(&self) -> Option<DoubtReason> {
        self.doubt
    }

    /// The application's own reference of the order
    /// ([`OrderRef`]), if it gave the operation one. Without it an intent
    /// can only be told apart by kind and time.
    pub fn reference(&self) -> Option<&OrderRef> {
        self.order.reference()
    }
}
