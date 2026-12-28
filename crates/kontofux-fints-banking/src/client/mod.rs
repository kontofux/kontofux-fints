//! The asynchronous facade: [`Bank`], the twin of
//! [`crate::blocking::Bank`] with `async` calls. Both run the same sans-IO
//! plans (docs/API.md §7); its methods are documented on the blocking twin.

mod builder;
mod exemption;
mod held;
mod orders;
mod read;
mod record;
mod session;
mod state;
mod trusted;

pub use self::builder::BankBuilder;

use kontofux_fints::client::Access;
pub use kontofux_fints::client::{BlockingStore, BoxStore, BoxTransport, DynStore, DynTransport, Store, Transport};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Resume, Step};
use kontofux_fints::setup::Setup;
use kontofux_fints::store::MemoryStore;
use kontofux_fints_formats::Limits;

use crate::error::Error;
use crate::plan::{self, Call, Facade, Fed, Next, Outcome, Plan, Request, SharedClock, Start};

/// The result of a call that may need the user: done, or a challenge to
/// answer with [`Bank::resume`].
pub type Stepped<V, O> = Result<Step<kontofux_fints::feedback::Reply<V>, O>, Error>;

/// One bank access in banking terms, for applications with an async
/// runtime: the twin of [`blocking::Bank`](crate::blocking::Bank), whose
/// documentation applies to every method. It needs no particular runtime:
/// the only things it awaits are its transport and store.
pub struct Bank<T, S = MemoryStore> {
    access: Access<T, S>,
    facade: Facade,
}

impl<T> Bank<T, MemoryStore> {
    /// The async twin of [`blocking::Bank::builder`](crate::blocking::Bank::builder).
    pub fn builder(setup: Setup, transport: T) -> BankBuilder<T, MemoryStore> {
        let clock = SharedClock::default();
        let access = Access::builder(setup, transport).clock(clock.clone());
        BankBuilder { access, clock, limits: Limits::default() }
    }
}

impl<T: Transport, S: Store> Bank<T, S> {
    /// The most requests one call sends for the pages of an answer.
    fn max_pages(&self) -> u32 {
        self.access.setup().limits().max_pages()
    }

    /// Starts a facade call and drives it to its result.
    async fn drive<O: Request>(
        &mut self,
        credentials: &Credentials,
        start: Result<Start<O>, Error>,
    ) -> Stepped<O::Value, O> {
        let Start { need, plan, call } = start?;
        self.facade.admit(self.access.dialog_state(), need)?;
        plan.begin(&mut self.facade);
        self.run(credentials, plan, call).await
    }

    /// Performs the calls of `plan` until it has its result: the only code
    /// of the blocking facade that is not shared.
    async fn run<O: Request>(
        &mut self,
        credentials: &Credentials,
        mut plan: Plan<O>,
        mut call: Call<O>,
    ) -> Stepped<O::Value, O> {
        loop {
            let fed = self.perform(credentials, call).await;
            match plan::feed(&mut self.facade, plan, fed) {
                Next::Call(next_plan, next_call) => (plan, call) = (next_plan, next_call),
                Next::Return(result) => return result,
            }
        }
    }

    /// Performs one call on the access.
    async fn perform<O: Request>(&mut self, credentials: &Credentials, call: Call<O>) -> Fed<O> {
        let access = &mut self.access;
        match call {
            Call::Open(adapt) => Fed::Stepped(adapt(access.open(credentials).await)),
            Call::Synchronize(adapt) => Fed::Stepped(adapt(access.synchronize(credentials).await)),
            Call::ListTanMedia(adapt) => Fed::Stepped(adapt(access.list_tan_media(credentials).await)),
            Call::Resynchronize => {
                Fed::Synchronized(access.synchronize(credentials).await.map(|step| step.into_done().is_ok()))
            }
            Call::Execute(op) => Fed::Stepped(access.execute(credentials, op).await),
            Call::List(op) => Fed::Listed(access.execute(credentials, op).await),
            Call::Recipients(op) => Fed::Recipients(access.execute(credentials, op).await),
            Call::Manage(op) => Fed::Stepped(access.manage(credentials, op).await),
            Call::Resume(resume) => Fed::Stepped(access.resume(credentials, resume).await),
            Call::End(with) => Fed::Ended(access.end(with.as_ref().unwrap_or(credentials)).await, with),
        }
    }

    /// The async twin of [`blocking::Bank::resume`](crate::blocking::Bank::resume).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn resume<O: Request>(&mut self, credentials: &Credentials, resume: Resume<O>) -> Stepped<O::Value, O> {
        let plan = self.facade.suspended_plan::<O>(self.access.dialog_state())?;
        self.run(credentials, plan, Call::Resume(resume)).await
    }

    /// The async twin of [`blocking::Bank::execute`](crate::blocking::Bank::execute).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn execute<O: kontofux_fints::op::Operation>(
        &mut self,
        credentials: &Credentials,
        op: O,
    ) -> Result<Step<kontofux_fints::feedback::Reply<O::Output>, O>, Error> {
        self.facade.admit(self.access.dialog_state(), plan::Need::Open)?;
        let result: Outcome<O::Output, O> = self.access.execute(credentials, op).await;
        self.facade.raw(result)
    }

    /// The async twin of [`blocking::Bank::resume_execute`](crate::blocking::Bank::resume_execute).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn resume_execute<O: kontofux_fints::op::Operation>(
        &mut self,
        credentials: &Credentials,
        resume: Resume<O>,
    ) -> Result<Step<kontofux_fints::feedback::Reply<O::Output>, O>, Error> {
        self.facade.resume_raw(self.access.dialog_state())?;
        let result: Outcome<O::Output, O> = self.access.resume(credentials, resume).await;
        self.facade.raw(result)
    }
}

impl<T, S> std::fmt::Debug for Bank<T, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bank").field("access", &self.access).finish_non_exhaustive()
    }
}
