//! What a driver keeps for its access: the record. Always there, in a store
//! or in memory (docs/API.md §4.1, rule 5).
//!
//! One record holds the state, the pending challenge and the open intents
//! of an access together, so the three cannot disagree: every change
//! replaces the whole record, compare-and-swap on its generation
//! (docs/ARCHITECTURE.md §11.1). This module is the bookkeeping and the
//! encoding; it does no I/O. The drivers call the store.
//!
//! ```text
//! envelope kind 'R' (crate::persist), sections:
//!   1  access     AccessId::to_bytes                      exactly once
//!   2  state      AccessState::to_bytes                   at most once
//!   3  challenge  kind: u8, dialog id, Challenge::to_bytes at most once
//!   4  intent     id: u64, kind: u8, stage: u8, message: u16,
//!                 year: u16, month, day, hour, minute, second: u8, dialog id,
//!                 reference, reason: u8                   an order in doubt
//!   5  accepted   as an intent, reason 0                  an order the bank
//!                                                         accepted, not yet
//!                                                         acknowledged
//!   a dialog id and a reference are one length byte followed by that many
//!   bytes; a reference of length zero is none; a reason is the code of a
//!   DoubtReason
//! ```
//!
//! Sections with other tags come from a newer release and are written back.
//!
//! The challenge's own bytes are read completely when the record is loaded.
//! A challenge that cannot be read does not refuse the record; it becomes an
//! order in doubt if it suspended an order, and is reported
//! ([`DamagedChallenge`]).

mod challenge;
mod codec;
mod damage;
mod orders;
#[cfg(test)]
mod tests;

pub(crate) use self::challenge::{Release, Released};
pub use crate::outcome::{DamagedChallenge, Intent, IntentId};

use self::codec::{decode_challenge, decode_intent, encode_challenge, encode_intent};
use crate::dialog::{OperationKind, OrderIntent, OrderStage};
use crate::error::Error;
use crate::limits::Limits;
use crate::outcome::DoubtReason;
use crate::persist::{self, Section};
use crate::sca::AnyChallenge;
use crate::setup::AccessId;
use crate::state::{AccessState, StateError};
use crate::store::{self, Durability, Generation, Record};
use crate::types::{DialogId, Timestamp};

const SECTION_ACCESS: u16 = 1;
const SECTION_STATE: u16 = 2;
const SECTION_CHALLENGE: u16 = 3;
const SECTION_INTENT: u16 = 4;
const SECTION_ACCEPTED: u16 = 5;

/// A pending challenge as the record holds it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StoredChallenge {
    pub(crate) kind: OperationKind,
    pub(crate) dialog: DialogId,
    pub(crate) bytes: Vec<u8>,
}

impl std::fmt::Debug for StoredChallenge {
    /// The bytes hold the order: only their size is printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredChallenge")
            .field("kind", &self.kind)
            .field("dialog", &self.dialog)
            .field("len", &self.bytes.len())
            .finish()
    }
}

/// One replacement of the record, ready for the store.
#[derive(Debug)]
pub(crate) struct Write {
    expected: Option<Generation>,
    record: Record,
    revision: u64,
    durability: Durability,
}

impl Write {
    /// The same write, made with `durability`.
    #[must_use]
    pub(crate) fn with_durability(mut self, durability: Durability) -> Self {
        self.durability = durability;
        self
    }

    /// Whether the driver depends on the write surviving a crash.
    pub(crate) fn durability(&self) -> Durability {
        self.durability
    }

    /// The generation the store must hold for the replacement to happen.
    pub(crate) fn expected(&self) -> Option<Generation> {
        self.expected
    }

    /// The new record.
    pub(crate) fn record(&self) -> &Record {
        &self.record
    }
}

/// The record of one access as the driver knows it, and how far the store
/// is behind.
///
/// It never drops an order: an order in doubt stays until it is resolved,
/// an accepted one until it is acknowledged. How many new orders it
/// admits is the driver's decision
/// ([`Limits::max_order_records`](crate::limits::Limits::max_order_records));
/// an order whose pending approval is given up is always taken.
#[derive(Debug)]
pub(crate) struct Journal {
    access: AccessId,
    /// The generation in the store; `None` while the store has no record.
    generation: Option<Generation>,
    /// The revision of the state in the store's record.
    saved_revision: Option<u64>,
    challenge: Option<StoredChallenge>,
    /// Orders with an unknown outcome.
    intents: Vec<Intent>,
    /// Orders the bank accepted, oldest first, until acknowledged.
    accepted: Vec<Intent>,
    preserved: Vec<Section>,
    /// Whether challenge or intents differ from the store's record.
    dirty: bool,
    /// Why the last write failed, until one succeeds.
    failure: Option<store::Error>,
    /// The pending challenge of the loaded record that could not be read.
    damaged: Option<DamagedChallenge>,
}

impl Journal {
    /// The journal of an access the store has no record of.
    pub(crate) fn new(access: AccessId) -> Self {
        Self {
            access,
            generation: None,
            saved_revision: None,
            challenge: None,
            intents: Vec::new(),
            accepted: Vec::new(),
            preserved: Vec::new(),
            dirty: false,
            failure: None,
            damaged: None,
        }
    }

    /// Reads the record a store returned for `access`, and the state inside
    /// it. The record is untrusted input: it is bounded, never half-read,
    /// and refused with [`Error::WrongAccess`] if it, or the state inside
    /// it, belongs to another access.
    ///
    /// A pending challenge whose own bytes cannot be read does not refuse
    /// the record: it is replaced by an order in doubt recorded at `now`, if
    /// it suspended one, and reported ([`Journal::damaged`]).
    pub(crate) fn decode(
        access: &AccessId,
        record: &Record,
        now: Timestamp,
        limits: &Limits,
    ) -> Result<(Self, Option<AccessState>), Error> {
        let mut journal = Self::new(access.clone());
        let mut owner = None;
        let mut state = None;
        // The envelope bounds the number of sections, and with it the lists.
        for section in persist::decode(persist::Kind::Record, record.bytes())? {
            match section.tag {
                SECTION_ACCESS if owner.is_none() => {
                    let read = AccessId::from_bytes(&section.bytes).map_err(|_| StateError::Corrupt);
                    owner = Some(read.map_err(|error| error.in_section("record owner"))?);
                }
                SECTION_STATE if state.is_none() => {
                    state = Some(AccessState::from_bytes_within(&section.bytes, limits)?);
                }
                SECTION_CHALLENGE if journal.challenge.is_none() => {
                    let read = decode_challenge(&section.bytes);
                    journal.challenge = Some(read.map_err(|error| error.in_section("pending challenge"))?);
                }
                SECTION_ACCESS | SECTION_STATE | SECTION_CHALLENGE => return Err(StateError::Corrupt.into()),
                SECTION_INTENT => {
                    let read = decode_intent(&section.bytes, true);
                    journal.intents.push(read.map_err(|error| error.in_section("order in doubt"))?);
                }
                SECTION_ACCEPTED => {
                    let read = decode_intent(&section.bytes, false);
                    journal.accepted.push(read.map_err(|error| error.in_section("accepted order"))?);
                }
                _ => journal.preserved.push(section),
            }
        }
        // A record that does not say whose it is cannot be trusted for anyone.
        if owner.ok_or(StateError::Corrupt)? != *access {
            return Err(Error::WrongAccess);
        }
        if state.as_ref().is_some_and(|state| !state.belongs_to(access)) {
            return Err(Error::WrongAccess);
        }
        journal.generation = Some(record.generation());
        journal.saved_revision = state.as_ref().map(AccessState::revision);
        journal.check_challenge(now);
        Ok((journal, state))
    }

    /// Reads the pending challenge's own bytes completely, as resuming it
    /// would. A damaged challenge cannot be answered, but its order may have
    /// been approved already: it becomes an order in doubt (stage
    /// [`OrderStage::Authorisation`], message number 0, the reference if it
    /// is still readable), recorded at `now`, and is reported. The record
    /// takes it whatever it holds already.
    fn check_challenge(&mut self, now: Timestamp) {
        let Some(stored) = &self.challenge else { return };
        let Err(error) = damage::check(stored) else { return };
        let Some(stored) = self.challenge.take() else { return };
        self.dirty = true;
        let intent = stored.kind.is_order().then(|| {
            let reference = AnyChallenge::from_parts(stored.kind, stored.bytes.clone()).reference();
            let order = OrderIntent::new(stored.kind, OrderStage::Authorisation, stored.dialog.clone(), 0)
                .with_reference(reference);
            self.doubt(&order, DoubtReason::ChallengeDropped, now)
        });
        self.damaged = Some(DamagedChallenge::new(stored.kind, stored.dialog, error, intent));
    }

    fn encode(&self, state: &AccessState) -> Vec<u8> {
        let mut sections = Vec::with_capacity(
            self.intents
                .len()
                .saturating_add(self.accepted.len())
                .saturating_add(self.preserved.len())
                .saturating_add(3),
        );
        sections.push(Section { tag: SECTION_ACCESS, bytes: self.access.to_bytes() });
        sections.push(Section { tag: SECTION_STATE, bytes: state.to_bytes() });
        if let Some(challenge) = &self.challenge {
            sections.push(Section { tag: SECTION_CHALLENGE, bytes: encode_challenge(challenge) });
        }
        sections
            .extend(self.intents.iter().map(|intent| Section { tag: SECTION_INTENT, bytes: encode_intent(intent) }));
        sections
            .extend(self.accepted.iter().map(|intent| Section { tag: SECTION_ACCEPTED, bytes: encode_intent(intent) }));
        sections.extend(self.preserved.iter().cloned());
        persist::encode(persist::Kind::Record, &sections)
    }

    /// The replacement that brings the store up to date; `None` if it is.
    pub(crate) fn pending(&self, state: &AccessState) -> Option<Write> {
        if !self.dirty && self.saved_revision == Some(state.revision()) {
            return None;
        }
        let next = self.generation.map_or(Generation::FIRST, Generation::next);
        Some(Write {
            expected: self.generation,
            record: Record::new(next, self.encode(state)),
            revision: state.revision(),
            durability: Durability::BestEffort,
        })
    }

    /// The replacement after something happened: `None` also for a record
    /// that was never written while neither it nor the state changed.
    pub(crate) fn pending_change(&self, state: &AccessState) -> Option<Write> {
        if self.saved_revision.is_none() && !self.dirty && state.revision() == 0 {
            return None;
        }
        self.pending(state)
    }

    /// The store accepted `write`.
    pub(crate) fn written(&mut self, write: &Write) {
        self.generation = Some(write.record.generation());
        self.saved_revision = Some(write.revision);
        self.dirty = false;
        self.failure = None;
    }

    /// A write after an answer of the bank failed: the store is behind.
    /// The first failure since the last successful write is kept: it is why
    /// the store is behind; a later attempt that fails (with a conflict,
    /// after a write the store applied despite reporting failure) does not
    /// hide it.
    pub(crate) fn failed(&mut self, error: store::Error) {
        if self.failure.is_none() {
            self.failure = Some(error);
        }
    }

    /// Why the store is behind, if it is.
    pub(crate) fn failure(&self) -> Option<&store::Error> {
        self.failure.as_ref()
    }

    /// The pending challenge of the loaded record that could not be read.
    pub(crate) fn damaged(&self) -> Option<&DamagedChallenge> {
        self.damaged.as_ref()
    }
}
