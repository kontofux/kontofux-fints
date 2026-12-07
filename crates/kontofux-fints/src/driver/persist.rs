//! When the record is written and what a failed write means
//! (docs/ARCHITECTURE.md §11.1), and the calls on the record that need no
//! bank.

use super::{Machine, Next};
use crate::error::Error;
use crate::feedback::{Diagnostic, Reply};
use crate::journal::{Intent, IntentId, Release, Write};
use crate::sca::AnyChallenge;
use crate::store::{self, Durability};

/// The moment of a write, which decides what a failure means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum When {
    /// Before a request that may execute an order: the write-ahead intent.
    /// A failure stops the request.
    BeforeOrder,
    /// Before the status request of a decoupled approval that the record
    /// holds: the record stands for the order already, so a failure is
    /// kept and the request sent (§11.1, persistence point 1).
    BeforeStatusRequest,
    /// After an answer of the bank: a failure is kept and noted on the
    /// result, never turned into the loss of the answer.
    AfterAnswer,
    /// Before a call returns: as after an answer, except that a record the
    /// store does not hold yet is not created by a call in which nothing
    /// happened, and the very record the store just refused is not tried
    /// again.
    BeforeReturn,
    /// The application asked for it (`save`, `resolve`, …): a failure is
    /// the call's error.
    Requested,
}

impl When {
    /// What the store must guarantee for a write at this moment: the
    /// write-ahead intent and what the application asked for must survive a
    /// crash; losing any other write leaves the record on the safe side (an
    /// intent not cleared is an order in doubt; state and challenges of
    /// reading calls are fetched again).
    fn durability(self) -> Durability {
        match self {
            Self::BeforeOrder | Self::Requested => Durability::Required,
            Self::BeforeStatusRequest | Self::AfterAnswer | Self::BeforeReturn => Durability::BestEffort,
        }
    }
}

impl Machine {
    /// Brings the store up to date at the moment `when`. The result is the
    /// store's failure only for [`When::BeforeOrder`] and
    /// [`When::Requested`]; otherwise a failure is kept
    /// ([`Machine::unsaved`]) and `Ok` returned.
    pub(crate) fn persist<'a>(&mut self, when: When) -> Next<'a, Result<(), store::Error>> {
        let write = match when {
            When::BeforeReturn => self.pending_change(),
            When::BeforeOrder | When::BeforeStatusRequest | When::AfterAnswer | When::Requested => {
                self.journal.pending(&self.state)
            }
        };
        let Some(write) = write.map(|write| write.with_durability(when.durability())) else {
            return Next::Ready(Ok(()));
        };
        Next::Persist(write, Box::new(move |m, write, done| Next::Ready(m.persisted(when, &write, done))))
    }

    /// As [`When::BeforeReturn`] wants it: `None` also when the record never
    /// changed, or is exactly the one the store refused last.
    fn pending_change(&self) -> Option<Write> {
        let write = self.journal.pending_change(&self.state)?;
        let repeated = self.last_refused.as_ref().is_some_and(|refused| refused.bytes() == write.record().bytes());
        (!repeated).then_some(write)
    }

    /// Takes note of the store's answer to `write`.
    fn persisted(&mut self, when: When, write: &Write, done: Result<(), store::Error>) -> Result<(), store::Error> {
        match done {
            Ok(()) => {
                self.last_refused = None;
                self.journal.written(write);
                Ok(())
            }
            Err(error) => {
                self.last_refused = Some(write.record().clone());
                match when {
                    When::BeforeOrder | When::Requested => Err(error),
                    When::BeforeStatusRequest | When::AfterAnswer | When::BeforeReturn => {
                        self.journal.failed(error);
                        Ok(())
                    }
                }
            }
        }
    }

    /// Notes on a reply that the store is behind, if it is.
    pub(crate) fn note<T>(&self, reply: &mut Reply<T>) {
        if let Some(failure) = self.unsaved() {
            reply.diagnostics.push(Diagnostic::NotSaved(failure.kind()));
        }
    }

    /// The orders with an unknown outcome.
    pub(crate) fn orders_in_doubt(&self) -> &[Intent] {
        self.journal.intents()
    }

    /// The orders the bank accepted and the application has not
    /// acknowledged.
    pub(crate) fn accepted_orders(&self) -> &[Intent] {
        self.journal.accepted()
    }

    /// The pending challenge of the loaded record that could not be read.
    pub(crate) fn damaged_challenge(&self) -> Option<&crate::journal::DamagedChallenge> {
        self.journal.damaged()
    }

    /// The pending challenge in the record.
    pub(crate) fn pending_challenge(&self) -> Option<AnyChallenge> {
        let stored = self.journal.challenge()?;
        Some(AnyChallenge::from_parts(stored.kind, stored.bytes.clone()))
    }
}

/// Writes the record if the store is behind.
pub(crate) fn save<'a>(m: &mut Machine) -> Next<'a, Result<(), Error>> {
    m.persist(When::Requested).map(m, |done| done.map_err(Error::Store))
}

/// Removes an order in doubt from the record; on a store failure nothing
/// changed.
pub(crate) fn resolve<'a>(m: &mut Machine, id: IntentId) -> Next<'a, Result<bool, Error>> {
    let Some(intent) = m.journal.settle(id) else { return Next::Ready(Ok(false)) };
    m.persist(When::Requested).then(m, move |m, done| {
        Next::Ready(done.map(|()| true).map_err(|error| {
            m.journal.reinstate(intent);
            Error::Store(error)
        }))
    })
}

/// Removes an accepted order from the record; on a store failure nothing
/// changed.
pub(crate) fn acknowledge<'a>(m: &mut Machine, id: IntentId) -> Next<'a, Result<bool, Error>> {
    let Some(intent) = m.journal.acknowledge(id) else { return Next::Ready(Ok(false)) };
    m.persist(When::Requested).then(m, move |m, done| {
        Next::Ready(done.map(|()| true).map_err(|error| {
            m.journal.reinstate_accepted(intent);
            Error::Store(error)
        }))
    })
}

/// Removes the pending challenge from the record unanswered; a decoupled
/// approval of an order becomes an order in doubt in the same write. On a
/// store failure nothing changed.
pub(crate) fn discard_challenge<'a>(m: &mut Machine) -> Next<'a, Result<bool, Error>> {
    let now = m.clock.now();
    let Some(released) = m.journal.release_any(Release::Discarded, now) else { return Next::Ready(Ok(false)) };
    m.persist(When::Requested).then(m, move |m, done| {
        Next::Ready(done.map(|()| true).map_err(|error| {
            m.journal.restore(released);
            Error::Store(error)
        }))
    })
}
