//! The orders of the record: in doubt until resolved, accepted until
//! acknowledged.

use super::{Intent, IntentId, Journal};
use crate::dialog::OrderIntent;
use crate::outcome::DoubtReason;
use crate::types::Timestamp;

impl Journal {
    /// The orders with an unknown outcome.
    pub(crate) fn intents(&self) -> &[Intent] {
        &self.intents
    }

    /// The orders the bank accepted and the application has not
    /// acknowledged, oldest first.
    pub(crate) fn accepted(&self) -> &[Intent] {
        &self.accepted
    }

    /// Records that a request which may execute `order` is about to be sent
    /// ([`DoubtReason::Interrupted`] until its answer says more). Nothing
    /// may be sent before this is in the store.
    pub(crate) fn begin(&mut self, order: &OrderIntent, now: Timestamp) -> IntentId {
        self.doubt(order, DoubtReason::Interrupted, now)
    }

    /// Records `order` as in doubt for `reason`.
    pub(crate) fn doubt(&mut self, order: &OrderIntent, reason: DoubtReason, now: Timestamp) -> IntentId {
        // Unique among the intents of the record, and never the id of an
        // intent that an earlier generation held.
        let newest = self.intents.iter().chain(&self.accepted).map(|intent| intent.id.0).max().unwrap_or(0);
        let generation = self.generation.map_or(0, |generation| generation.get());
        let id = IntentId(newest.max(generation).saturating_add(1));
        self.intents.push(Intent { id, order: order.clone(), recorded: now, doubt: Some(reason) });
        self.dirty = true;
        id
    }

    /// What an answer said about the order in doubt `id`.
    pub(crate) fn set_reason(&mut self, id: IntentId, reason: DoubtReason) {
        if let Some(intent) = self.intents.iter_mut().find(|intent| intent.id == id) {
            self.dirty |= intent.doubt != Some(reason);
            intent.doubt = Some(reason);
        }
    }

    /// Why the order in doubt `id` is in doubt.
    pub(crate) fn reason(&self, id: IntentId) -> Option<DoubtReason> {
        self.intents.iter().find(|intent| intent.id == id).and_then(|intent| intent.doubt)
    }

    /// The request recorded as `id` certainly did not execute its order
    /// (declined, superseded by a challenge, never sent), or the user
    /// resolved it: removes the intent and returns it.
    pub(crate) fn settle(&mut self, id: IntentId) -> Option<Intent> {
        let position = self.intents.iter().position(|intent| intent.id == id)?;
        self.dirty = true;
        Some(self.intents.remove(position))
    }

    /// The bank accepted the order of the request recorded as `id`: the
    /// intent stops being in doubt and is kept for the application to
    /// acknowledge. The same write that clears the doubt records the
    /// acceptance, so no crash can leave neither. Nothing is ever dropped
    /// to make room.
    pub(crate) fn accept(&mut self, id: IntentId) {
        if let Some(mut intent) = self.settle(id) {
            intent.doubt = None;
            self.accepted.push(intent);
        }
    }

    /// The application took note of the accepted order `id`: removes and
    /// returns it.
    pub(crate) fn acknowledge(&mut self, id: IntentId) -> Option<Intent> {
        let position = self.accepted.iter().position(|intent| intent.id == id)?;
        self.dirty = true;
        Some(self.accepted.remove(position))
    }

    /// Puts back an accepted order whose acknowledgement could not be
    /// stored.
    pub(crate) fn reinstate_accepted(&mut self, intent: Intent) {
        self.accepted.push(intent);
        self.accepted.sort_by_key(|intent| intent.id);
        self.dirty = true;
    }

    /// Puts back an intent whose removal could not be stored.
    pub(crate) fn reinstate(&mut self, intent: Intent) {
        self.intents.push(intent);
        self.intents.sort_by_key(|intent| intent.id);
        self.dirty = true;
    }
}
