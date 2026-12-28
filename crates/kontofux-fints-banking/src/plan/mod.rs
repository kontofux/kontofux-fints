//! The facade's calls as sans-IO plans (docs/API.md §7, "Facade"): both
//! `Bank`s run the same plans and differ only in whether they await the
//! access.
//!
//! A facade call is a [`Start`]: what it needs of the dialog, its plan and
//! its first [`Call`] on the access. The `Bank` performs the call, feeds the
//! result to [`feed`], and performs what comes back until the plan returns a
//! value, an error or a challenge. A plan that waits for the user is kept in
//! the [`Facade`] state until [`Facade::suspended_plan`] hands it to
//! `resume`.

mod facade;
mod single;

use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{Login, Operation, PendingTransactions, RecipientAccounts, Synchronize, TanMedia};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Resume, Step};
use kontofux_fints::types::SegmentId;

pub(crate) use self::facade::{Facade, SharedClock};
pub(crate) use self::single::Single;
use crate::error::{Error, Gap, Incomplete};

/// What a call of the protocol library returns.
pub type Outcome<V, O> = Result<Step<Reply<V>, O>, kontofux_fints::Error>;

/// Turns the result of a call of another operation `F` into one of `O`:
/// the identity where `F` is `O`, which the plans that use it are.
pub type Adapt<F, O> = fn(Outcome<<F as Operation>::Output, F>) -> Outcome<<O as Operation>::Output, O>;

/// A plan: a facade call between two calls on the access.
pub type Plan<O> = Box<dyn Steps<O>>;

/// What the `Bank` does on the access next.
pub enum Call<O: Operation> {
    /// `open`: the login.
    Open(Adapt<Login, O>),
    /// `synchronize`.
    Synchronize(Adapt<Synchronize, O>),
    /// `list_tan_media`, in a dialog of its own.
    ListTanMedia(Adapt<TanMedia, O>),
    /// `synchronize` again, for a login the bank refused for the system id;
    /// fed back as [`Fed::Synchronized`]. A challenge is dropped: the user
    /// synchronises then.
    Resynchronize,
    /// `execute` in the open dialog.
    Execute(O),
    /// `execute` of the bank's list of pending transactions in the open
    /// dialog, beside the call's own operation; fed back as
    /// [`Fed::Listed`].
    List(PendingTransactions),
    /// `execute` of the bank's list of recipient accounts in the open
    /// dialog, before the transfer to one of them; fed back as
    /// [`Fed::Recipients`].
    Recipients(RecipientAccounts),
    /// `manage`: the operation in a dialog of its own.
    Manage(O),
    /// `resume` with the answer to a challenge.
    Resume(Resume<O>),
    /// `end`, with these credentials or the call's; fed back as
    /// [`Fed::Ended`] with the credentials.
    End(Option<Credentials>),
}

/// What a [`Call`] returned.
pub enum Fed<O: Operation> {
    /// The result of a call that may need the user.
    Stepped(Outcome<O::Output, O>),
    /// Whether [`Call::Resynchronize`] synchronised without the user.
    Synchronized(Result<bool, kontofux_fints::Error>),
    /// The result of [`Call::List`].
    Listed(Outcome<<PendingTransactions as Operation>::Output, PendingTransactions>),
    /// The result of [`Call::Recipients`].
    Recipients(Outcome<<RecipientAccounts as Operation>::Output, RecipientAccounts>),
    /// The end of the dialog, and the credentials it was ended with.
    Ended(Result<Reply<()>, kontofux_fints::Error>, Option<Credentials>),
}

/// What a plan does with a result.
pub enum Turn<O: Request> {
    /// Another call on the access.
    Call(Call<O>),
    /// The facade call is finished.
    Done(Reply<O::Value>),
}

/// What a plan does with a challenge.
pub enum Flow<O: Operation> {
    /// Hands it to the application and waits for `resume`.
    Suspend(Challenge<O>),
    /// Answers it itself.
    Answer(Resume<O>),
}

/// The steps of one facade call over the operation `O`. Every method gets
/// the result of the call before; none performs I/O.
pub trait Steps<O: Request>: Send + 'static {
    /// A reply of the bank.
    fn answer(&mut self, reply: Reply<O::Output>) -> Result<Turn<O>, Error>;

    /// A challenge: handed to the application unless the plan answers it.
    fn challenge(&mut self, challenge: Challenge<O>) -> Result<Flow<O>, Error> {
        Ok(Flow::Suspend(challenge))
    }

    /// A failed call: its error, unless the plan recovers.
    fn failed(&mut self, error: kontofux_fints::Error) -> Result<Turn<O>, Error> {
        Err(error.into())
    }

    /// The result of [`Call::Resynchronize`]; only plans that make that
    /// call receive it.
    fn synchronized(&mut self, _result: Result<bool, kontofux_fints::Error>) -> Result<Turn<O>, Error> {
        Err(Error::Busy)
    }

    /// The result of [`Call::List`]; only plans that make that call receive
    /// it.
    fn listed(
        &mut self,
        _outcome: Outcome<<PendingTransactions as Operation>::Output, PendingTransactions>,
    ) -> Result<Turn<O>, Error> {
        Err(Error::Busy)
    }

    /// The result of [`Call::Recipients`]; only plans that make that call
    /// receive it.
    fn recipients(
        &mut self,
        _outcome: Outcome<<RecipientAccounts as Operation>::Output, RecipientAccounts>,
    ) -> Result<Turn<O>, Error> {
        Err(Error::Busy)
    }

    /// The result of [`Call::End`]; only plans that make that call receive
    /// it.
    fn ended(
        &mut self,
        _result: Result<Reply<()>, kontofux_fints::Error>,
        _credentials: Option<Credentials>,
    ) -> Result<Turn<O>, Error> {
        Err(Error::Busy)
    }

    /// What the finished value itself lacks, beside what the bank reported
    /// (an unreadable entry of a statement).
    fn gaps(&self, _value: &O::Value) -> Vec<Gap> {
        Vec::new()
    }

    /// Marks the finished value with the number of calls on the access so
    /// far (fetched documents, whose acknowledgement must follow at once).
    fn stamp(&self, _value: &mut O::Value, _exchanges: u64) {}

    /// The call was admitted and its first request goes out: forgets in
    /// `facade` what its answer replaces.
    fn begin(&self, _facade: &mut Facade) {}

    /// Keeps in `facade` what later calls of the dialog need of the
    /// finished value (the bank's list of recipient accounts). Also for a
    /// value with gaps, which the application gets as
    /// [`Error::Incomplete`]: its diagnostics say so.
    fn remember(&self, _reply: &Reply<O::Value>, _facade: &mut Facade) {}
}

pub(crate) mod sealed {
    /// The operations the facade runs as calls of its own: closed, so that
    /// every one has a plan.
    pub trait Sealed: kontofux_fints::op::Operation {
        /// The plan of this operation alone, one request and its answer
        /// with nothing gathered before: for a prepared order, a deletion
        /// or a cancellation, and for a challenge that was not returned in
        /// this process (loaded from the record after a restart). `None`
        /// where the call gathers across answers what a new process no
        /// longer has.
        fn alone() -> Option<super::Plan<Self>>
        where
            Self: super::Request;

        /// The call that submits the prepared `order`: the order itself,
        /// unless something has to be asked before it.
        fn submission(
            order: crate::orders::PreparedOrder<Self>,
            _facade: &super::Facade,
            _max_pages: u32,
        ) -> Result<super::Start<Self>, crate::error::Error>
        where
            Self: super::Request,
        {
            let plan = Self::alone().ok_or(crate::error::Error::Busy)?;
            Ok(super::Start { need: super::Need::Open, plan, call: super::Call::Execute(order.order) })
        }
    }
}

/// An operation of the protocol library that the facade runs as a call of
/// its own, with the value it makes of it.
///
/// It ties a challenge to its continuation: a call that returns
/// `Step<_, O>` is continued with [`resume`](crate::blocking::Bank::resume)
/// for `O`. Sealed: the set is the facade's.
pub trait Request: sealed::Sealed {
    /// What the application gets. (Named apart from
    /// [`Operation::Output`], the protocol library's result of the same
    /// operation.)
    type Value: std::fmt::Debug + Send + Sync + 'static;
}

/// What a facade call needs of the dialog before it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    /// The dialog the application opened with `login`.
    Open,
    /// No dialog: the call runs in one of its own.
    Closed,
    /// Either.
    Any,
}

/// The start of a facade call.
pub struct Start<O: Request> {
    pub(crate) need: Need,
    pub(crate) plan: Plan<O>,
    pub(crate) call: Call<O>,
}

impl<O: Request> Start<O> {
    /// A call that needs `need`, starts with `call` and goes on with `plan`.
    pub(crate) fn new(need: Need, plan: impl Steps<O>, call: Call<O>) -> Self {
        Self { need, plan: Box::new(plan), call }
    }
}

/// What the `Bank` does after [`feed`].
pub(crate) enum Next<O: Request> {
    /// Performs the call and feeds its result to the plan.
    Call(Plan<O>, Call<O>),
    /// Returns this to the application.
    Return(Result<Step<Reply<O::Value>, O>, Error>),
}

/// Feeds the result of a call to `plan`: the next call, or what the facade
/// call returns. A plan that hands out a challenge is kept in `facade`; a
/// finished value with a gap becomes [`Error::Incomplete`].
pub(crate) fn feed<O: Request>(facade: &mut Facade, mut plan: Plan<O>, fed: Fed<O>) -> Next<O> {
    facade.exchanged();
    let turn = match fed {
        Fed::Stepped(Ok(Step::Done(reply))) => plan.answer(reply),
        Fed::Stepped(Ok(Step::Challenge(challenge))) => match plan.challenge(challenge) {
            Ok(Flow::Suspend(challenge)) => {
                facade.suspend(plan);
                return Next::Return(Ok(Step::Challenge(challenge)));
            }
            Ok(Flow::Answer(resume)) => Ok(Turn::Call(Call::Resume(resume))),
            Err(error) => Err(error),
        },
        Fed::Stepped(Err(error)) => plan.failed(error),
        Fed::Synchronized(result) => plan.synchronized(result),
        Fed::Listed(outcome) => plan.listed(outcome),
        Fed::Recipients(outcome) => plan.recipients(outcome),
        Fed::Ended(result, credentials) => plan.ended(result, credentials),
    };
    match turn {
        Ok(Turn::Call(call)) => Next::Call(plan, call),
        Ok(Turn::Done(mut reply)) => {
            plan.stamp(reply.value_mut(), facade.exchanges());
            plan.remember(&reply, facade);
            Next::Return(complete(plan.as_ref(), reply).map(Step::Done))
        }
        Err(error) => Next::Return(Err(error)),
    }
}

/// `reply`, or [`Error::Incomplete`] with it inside where the bank or the
/// plan found a gap. Never for an order: the bank executed it, and an error
/// would say it was not; its gaps stay diagnostics of the
/// reply.
fn complete<O: Request>(plan: &dyn Steps<O>, reply: Reply<O::Value>) -> Result<Reply<O::Value>, Error> {
    if O::KIND.is_order() {
        return Ok(reply);
    }
    let mut gaps = crate::error::incomplete::reported(reply.diagnostics());
    gaps.extend(plan.gaps(reply.value()));
    match gaps.is_empty() {
        true => Ok(reply),
        false => Err(Error::Incomplete(Incomplete::new(gaps, reply))),
    }
}

/// The value of a call whose requests are all `without_tan`: never a
/// challenge. A bank that wants strong authentication for `segment` is
/// [`NotOffered::AuthenticationRequired`], whether its `HIPINS` says so or
/// its answer ([`Error::or_needs_tan`]).
pub(crate) fn unattended<V, O: Operation>(
    step: Result<Step<Reply<V>, O>, Error>,
    segment: SegmentId,
) -> Result<Reply<V>, Error> {
    settled(step).map_err(|error| error.or_needs_tan(segment))
}

/// The value of a call that never hands out a challenge: its plan answers
/// every one itself, or its requests cannot get one.
pub(crate) fn settled<V, O: Operation>(step: Result<Step<Reply<V>, O>, Error>) -> Result<Reply<V>, Error> {
    match step? {
        Step::Done(reply) => Ok(reply),
        Step::Challenge(_) => Err(Error::Busy),
    }
}
