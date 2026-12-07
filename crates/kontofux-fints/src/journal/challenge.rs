//! The record's one slot for a pending challenge, and the one function by
//! which a challenge leaves it (docs/API.md §4.1).

use super::{IntentId, Journal, StoredChallenge};
use crate::outcome::DoubtReason;
use crate::sca::AnyChallenge;
use crate::types::{DialogId, Timestamp};

/// Why a stored challenge leaves the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Release {
    /// A request answering it is about to be sent.
    Answered,
    /// The application cancelled it. The engine names the order a cancelled
    /// approval leaves in doubt, also for a challenge the record never held
    /// ([`Journal::cancelled`]).
    Cancelled,
    /// The application discarded it unanswered.
    Discarded,
    /// The next challenge takes its place.
    Replaced,
    /// Another request goes out in its dialog: nothing can answer it any
    /// more.
    DialogContinued,
}

/// A challenge taken out of the record, and the order in doubt that took
/// its place, until the store has the change.
#[derive(Debug)]
pub(crate) struct Released {
    challenge: StoredChallenge,
    intent: Option<IntentId>,
}

impl Journal {
    /// The pending challenge in the record.
    pub(crate) fn challenge(&self) -> Option<&StoredChallenge> {
        self.challenge.as_ref()
    }

    /// Records the challenge that is about to be handed to the application.
    /// One that was pending before leaves the record ([`Release::Replaced`]).
    pub(crate) fn remember(&mut self, challenge: StoredChallenge, now: Timestamp) {
        if self.challenge.as_ref().is_some_and(|pending| *pending != challenge) {
            self.release_any(Release::Replaced, now);
        }
        self.challenge = Some(challenge);
        self.dirty = true;
    }

    /// Takes the stored challenge out if it suspends an operation in
    /// `dialog` ([`Journal::release_any`]).
    pub(crate) fn release(&mut self, dialog: &DialogId, reason: Release, now: Timestamp) -> Option<Released> {
        if self.challenge.as_ref().is_some_and(|challenge| challenge.dialog == *dialog) {
            return self.release_any(reason, now);
        }
        None
    }

    /// Takes the stored challenge out, whatever it suspends. Every path that
    /// gives a pending challenge up unanswered goes through here: a
    /// decoupled approval of an order becomes an order in doubt
    /// ([`DoubtReason::ChallengeDropped`]) in the same write, whatever the
    /// record holds already, because the user may have approved it on the
    /// other device (PINTAN B.4.2.2; docs/API.md §4.1). A TAN or payee
    /// challenge that was never answered authorised nothing.
    pub(crate) fn release_any(&mut self, reason: Release, now: Timestamp) -> Option<Released> {
        let challenge = self.challenge.take()?;
        self.dirty = true;
        let given_up = !matches!(reason, Release::Answered | Release::Cancelled);
        let approval = given_up
            .then(|| AnyChallenge::from_parts(challenge.kind, challenge.bytes.clone()).approval_in_doubt())
            .flatten();
        let intent = approval.map(|order| self.doubt(&order, DoubtReason::ChallengeDropped, now));
        Some(Released { challenge, intent })
    }

    /// The application cancelled the challenge of `dialog`; `in_doubt` is
    /// the order of a cancelled decoupled approval, as the engine names it
    /// ([`crate::dialog::Unanswered::Cancelled`]), which becomes the order
    /// in doubt whose id this returns.
    pub(crate) fn cancelled(
        &mut self,
        dialog: &DialogId,
        in_doubt: Option<&crate::dialog::OrderIntent>,
        now: Timestamp,
    ) -> Option<IntentId> {
        drop(self.release(dialog, Release::Cancelled, now));
        in_doubt.map(|order| self.doubt(order, DoubtReason::ChallengeDropped, now))
    }

    /// Puts a released challenge back, because nothing left the machine
    /// after all or the store did not take the change, and takes back the
    /// order in doubt that replaced it.
    pub(crate) fn restore(&mut self, released: Released) {
        if let Some(id) = released.intent {
            self.settle(id);
        }
        self.challenge = Some(released.challenge);
        self.dirty = true;
    }
}
