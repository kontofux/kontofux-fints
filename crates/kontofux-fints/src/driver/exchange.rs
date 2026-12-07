//! One request and its answer, with the persistence points of the record
//! (docs/ARCHITECTURE.md §11.1): what is written before the request leaves,
//! what after its answer, and what a lost answer leaves behind.

pub(crate) use super::flows::{Opener, Settles, Storable};
use super::persist::When;
use super::{Machine, Next, Outbound};
use crate::dialog::{Flow, Progress, Transmit};
use crate::error::{Error, TanProblem};
use crate::journal::{IntentId, Release, Released};
use crate::outcome::{DoubtReason, InDoubt, OrderStage};
use crate::trace::Direction;
use crate::transport::{self, Delivery};

/// The result of a flow once no further round trip is needed.
pub(crate) enum Settled<F: Flow> {
    Challenge(F::Challenge),
    Done(F::Done),
}

/// Why a flow stopped without a result.
pub(crate) enum Halt<F: Flow> {
    /// Nothing of the request left the machine: the transport said so, or
    /// the store could not record the intent first. The request can give
    /// back what it was built from.
    Unsent(Box<Transmit<F>>, Error),
    /// The exchange failed; the dialog went with it.
    Failed(Error),
}

impl<F: Flow> Halt<F> {
    /// The error, for flows whose request has nothing to give back.
    pub(crate) fn into_error(self) -> Error {
        match self {
            Self::Unsent(_, error) | Self::Failed(error) => error,
        }
    }
}

/// What driving a request to its end gives.
pub(crate) type Driven<F> = Result<Settled<F>, Halt<F>>;

/// How the record treats one request besides its order.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Options {
    /// The request belongs to a call with a dialog of its own: a challenge
    /// it ends in says so ([`Storable::mark_alone`]).
    pub(crate) alone: bool,
    /// The intent of an earlier attempt of the same answer, in doubt,
    /// which this request's answer may replace (`calls::resume`).
    pub(crate) supersedes: Option<IntentId>,
    /// The request gives the answer to a challenge again in a new dialog
    /// (`calls::resume`): a TAN the bank calls used was used by the first
    /// attempt ([`Machine::used_before`]).
    pub(crate) repeat: bool,
}

/// What the record holds for a request in flight.
#[derive(Debug)]
struct Flight {
    /// The write-ahead intent of a request that may execute an order.
    intent: Option<IntentId>,
    /// The stored challenge of the request's dialog, taken out of the
    /// record with the intent being added.
    released: Option<Released>,
    options: Options,
}

impl Flight {
    /// The moment of the write before the request of this flight, which has
    /// an intent. The status request of a decoupled approval the record
    /// held needs no durable write: until the write is stored, the store
    /// still holds the approval (or the intent of the order it continues),
    /// and an approval given up unanswered becomes an order in doubt
    /// (§11.1 row 13a), so a lost write cannot lose the order. Every other
    /// request that may execute an order waits for its intent.
    fn write_ahead<F: Flow>(&self, transmit: &Transmit<F>) -> When {
        let status_request = transmit.order().is_some_and(|order| order.stage() == OrderStage::StatusRequest);
        if status_request && self.released.is_some() { When::BeforeStatusRequest } else { When::BeforeOrder }
    }
}

/// What the answer said about the order of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    Accepted,
    /// A new challenge: the order waits for the user.
    Pending,
    InDoubt(DoubtReason),
    NotExecuted,
}

/// The error a flow ended in, wherever it is.
fn error_mut<F: Flow>(progress: &mut Result<Progress<F>, Error>) -> Option<&mut Error>
where
    F::Done: Settles,
{
    match progress {
        Ok(Progress::Done(done)) => done.error_mut(),
        Ok(Progress::Challenge(_)) => None,
        Err(error) => Some(error),
    }
}

fn fate<F: Flow>(progress: &mut Result<Progress<F>, Error>) -> Fate
where
    F::Done: Settles,
{
    match progress {
        Ok(Progress::Challenge(_)) => return Fate::Pending,
        Ok(Progress::Done(done)) if done.accepted() => return Fate::Accepted,
        _ => {}
    }
    match error_mut(progress) {
        Some(Error::InDoubt(doubt)) => Fate::InDoubt(doubt.reason()),
        _ => Fate::NotExecuted,
    }
}

/// Sends `transmit` and reads its answer, keeping the record in step: an
/// order is not sent unless its intent is written; the answer is never lost
/// to a failing store.
pub(crate) fn exchange<'a, F, K>(
    m: &mut Machine,
    transmit: Transmit<F>,
    keys: K,
    options: Options,
) -> Next<'a, Driven<F>>
where
    F: Flow + 'a,
    F::Challenge: Storable + Send,
    F::Done: Settles + Send,
    K: Opener<F> + 'a,
{
    let flight = m.depart(&transmit, options);
    if flight.intent.is_none() {
        return send(transmit, keys, flight);
    }
    // Write-ahead: an order is not sent unless its intent is stored.
    m.persist(flight.write_ahead(&transmit)).then(m, move |m, written| match written {
        Ok(()) => send(transmit, keys, flight),
        Err(error) => {
            m.aborted(flight);
            Next::Ready(Err(Halt::Unsent(Box::new(transmit), Error::Store(error))))
        }
    })
}

fn send<'a, F, K>(transmit: Transmit<F>, keys: K, flight: Flight) -> Next<'a, Driven<F>>
where
    F: Flow + 'a,
    F::Challenge: Storable + Send,
    F::Done: Settles + Send,
    K: Opener<F> + 'a,
{
    let request = Outbound::new(transmit.request());
    Next::Send(request, Box::new(move |m, request, answer| m.answered(transmit, keys, flight, &request, answer)))
}

impl Machine {
    /// Before a request is handed to the transport: records what the store
    /// must know first. For a request that may execute an order that is the
    /// write-ahead intent ([`DoubtReason::Interrupted`] until the answer
    /// says more). A stored challenge of the request's dialog leaves the
    /// record in the same step: answered by this request, or given up
    /// because the dialog moves on without it.
    fn depart<F: Flow>(&mut self, transmit: &Transmit<F>, options: Options) -> Flight {
        let now = self.clock.now();
        let released = transmit.dialog().and_then(|dialog| {
            let reason = if transmit.answers() { Release::Answered } else { Release::DialogContinued };
            self.journal.release(dialog, reason, now)
        });
        let intent = transmit.order().map(|order| self.journal.begin(order, now));
        Flight { intent, released, options }
    }

    /// Nothing of the request left the machine: the record is as it was
    /// before [`Machine::depart`].
    fn aborted(&mut self, flight: Flight) {
        if let Some(id) = flight.intent {
            self.journal.settle(id);
        }
        if let Some(released) = flight.released {
            self.journal.restore(released);
        }
    }

    /// The transport's result for a request that was handed to it.
    fn answered<'a, F, K>(
        &mut self,
        transmit: Transmit<F>,
        keys: K,
        flight: Flight,
        request: &Outbound,
        answer: Result<Vec<u8>, transport::Error>,
    ) -> Next<'a, Driven<F>>
    where
        F: Flow + 'a,
        F::Challenge: Storable + Send,
        F::Done: Settles + Send,
        K: Opener<F> + 'a,
    {
        let response = match answer {
            Err(error) if error.delivery() == Delivery::NotSent => {
                self.aborted(flight);
                let halt = Halt::Unsent(Box::new(transmit), crate::Error::Transport(error));
                return self.persist(When::BeforeReturn).map(self, move |_| Err(halt));
            }
            Err(error) => {
                self.trace(Direction::Sent, request.bytes());
                let mut error = transmit.transport_failed(error);
                self.lost(&flight, &mut error);
                return self.persist(When::AfterAnswer).map(self, move |_| Err(Halt::Failed(error)));
            }
            Ok(response) => response,
        };
        self.trace(Direction::Sent, request.bytes());
        let mut progress = self.receive(transmit, &response, keys.keys());
        self.arrived(flight, &mut progress);
        // State, a new challenge and the settled intent, in one write,
        // before anything is handed to the caller.
        self.persist(When::AfterAnswer).map(self, move |_| match progress {
            Ok(Progress::Challenge(challenge)) => Ok(Settled::Challenge(challenge)),
            Ok(Progress::Done(done)) => Ok(Settled::Done(done)),
            Err(error) => Err(Halt::Failed(error)),
        })
    }

    /// The transport failed after the request of `flight` may have left:
    /// its intent stays in the record, and the error names it.
    fn lost(&mut self, flight: &Flight, error: &mut Error) {
        if let (Some(id), Error::InDoubt(doubt)) = (flight.intent, error) {
            doubt.set_intent(id);
            self.journal.set_reason(id, doubt.reason());
        }
    }

    /// The bank answered and the engine read the answer.
    ///
    /// The intent leaves the doubt when the outcome is definite: an
    /// accepted order moves to the accepted orders in the same step, so the
    /// fact survives a crash before the application has taken note of it; a
    /// declined order, one that goes on as a challenge or one that the
    /// error says was not executed leaves the record. After
    /// [`Error::InDoubt`], the only error that leaves an order open, it
    /// stays with the reason, and the error names it ([`InDoubt::intent`]).
    /// A new challenge enters the record before it is handed out.
    fn arrived<F: Flow>(&mut self, flight: Flight, progress: &mut Result<Progress<F>, Error>)
    where
        F::Challenge: Storable,
        F::Done: Settles,
    {
        if flight.options.repeat {
            self.used_before(&flight, progress);
        }
        let fate = fate(progress);
        if let Some(id) = flight.intent {
            match fate {
                Fate::Accepted => {
                    self.journal.accept(id);
                    if let Ok(Progress::Done(done)) = progress {
                        done.name_intent(id);
                    }
                }
                Fate::InDoubt(reason) => {
                    self.journal.set_reason(id, reason);
                    if let Some(Error::InDoubt(doubt)) = error_mut(progress) {
                        doubt.set_intent(id);
                    }
                }
                Fate::Pending | Fate::NotExecuted => drop(self.journal.settle(id)),
            }
        }
        if let Some(previous) = flight.options.supersedes {
            self.superseded(previous, fate, progress);
        }
        if let Ok(Progress::Challenge(challenge)) = progress {
            if flight.options.alone {
                challenge.mark_alone();
            }
            if let Some(stored) = challenge.stored() {
                let now = self.clock.now();
                self.journal.remember(stored, now);
            }
        }
    }

    /// The repeat of a TAN answer refused with 9943 "TAN bereits verbraucht"
    /// [Codes B.4]: the only place the TAN can have been used is the first
    /// attempt, so the bank processed it, and the premise of the repeat (the
    /// bank refused the first message before it authorised anything) was
    /// wrong. The order is in doubt, with the refusal as cause. A read has
    /// no order (no intent): its used TAN stays what it is.
    fn used_before<F: Flow>(&self, flight: &Flight, progress: &mut Result<Progress<F>, Error>)
    where
        F::Done: Settles,
    {
        let Some(id) = flight.intent else { return };
        let Some(error) = error_mut(progress) else { return };
        if !matches!(error, Error::WrongTan(refusal) if refusal.problem() == TanProblem::AlreadyUsed) {
            return;
        }
        let intent = self.journal.intents().iter().find(|intent| intent.id == id);
        let reference = intent.and_then(|intent| intent.reference().cloned());
        let cause = std::mem::replace(error, Error::Cancelled);
        *error = Error::InDoubt(InDoubt::new(DoubtReason::AnswerOpen).with_cause(cause).with_reference(reference));
    }

    /// The answer of a request that gave an answer again in a new dialog
    /// meets the intent `previous` that the first attempt left in doubt.
    /// Only a fate that carries the order forward replaces it: accepted, a
    /// new challenge, or in doubt itself (one order is in doubt once). A
    /// rejection of the repeat says nothing about the first attempt: the
    /// earlier doubt stays, and the error says so, with the rejection as
    /// its cause.
    pub(super) fn superseded<F: Flow>(
        &mut self,
        previous: IntentId,
        fate: Fate,
        progress: &mut Result<Progress<F>, Error>,
    ) where
        F::Done: Settles,
    {
        if fate != Fate::NotExecuted {
            self.journal.settle(previous);
            return;
        }
        let Some(error) = error_mut(progress) else { return };
        let reason = self.journal.reason(previous).unwrap_or(DoubtReason::StatusUnknown);
        let reference =
            self.journal.intents().iter().find(|intent| intent.id == previous).and_then(|i| i.reference().cloned());
        let cause = std::mem::replace(error, Error::Cancelled);
        let mut doubt = InDoubt::new(reason).with_cause(cause).with_reference(reference);
        doubt.set_intent(previous);
        *error = Error::InDoubt(doubt);
    }
}
