//! A pending challenge that the record held but that could not be read.

use super::IntentId;
use crate::dialog::OperationKind;
use crate::state::StateError;
use crate::types::DialogId;

/// The record the store returned held a pending challenge that cannot be
/// read (docs/ARCHITECTURE.md §11.1, "A damaged challenge").
///
/// The rest of the record is used as it is. The challenge cannot be shown
/// or answered, and its order may have been approved already (on another
/// device, for a decoupled method), so the access does not drop it: a
/// challenge that suspends an order becomes an order in doubt, listed by
/// `Access::orders_in_doubt` under [`DamagedChallenge::intent`]. The
/// repaired record is written at the next persistence point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedChallenge {
    kind: OperationKind,
    dialog: DialogId,
    error: StateError,
    intent: Option<IntentId>,
}

impl DamagedChallenge {
    pub(crate) fn new(kind: OperationKind, dialog: DialogId, error: StateError, intent: Option<IntentId>) -> Self {
        Self { kind, dialog, error, intent }
    }

    /// The kind of operation the challenge suspended, as the record names
    /// it.
    pub fn kind(&self) -> OperationKind {
        self.kind
    }

    /// The dialog the challenge belonged to.
    pub fn dialog(&self) -> &DialogId {
        &self.dialog
    }

    /// What is wrong with the persisted challenge.
    pub fn error(&self) -> &StateError {
        &self.error
    }

    /// The order in doubt that took the challenge's place; `None` if the
    /// challenge suspended no order (a login, or a request that only
    /// reads), which then is simply gone.
    pub fn intent(&self) -> Option<IntentId> {
        self.intent
    }
}
