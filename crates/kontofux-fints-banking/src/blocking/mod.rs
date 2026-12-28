//! The blocking facade: [`Bank`], for applications without an async
//! runtime. Its twin [`crate::client::Bank`] has the same methods with
//! `async`; both run the same sans-IO plans (docs/API.md §7).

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

use kontofux_fints::blocking::Access;
pub use kontofux_fints::blocking::{Store, Transport};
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

/// One bank access in banking terms: setup, the dialog, reading, orders.
///
/// A `Bank` owns its access to the bank and the one dialog of it:
/// [`Bank::login`] opens it, every call works in it, [`Bank::logout`] ends
/// it. A call that returns a challenge waits inside the challenge; answer
/// it with [`Bank::resume`] (any call, the login included) before anything
/// else ([`Error::Busy`] otherwise). Calls that need no login
/// ([`Bank::synchronize`], [`Bank::tan_media`]) run in a dialog of their own.
///
/// The credentials are passed to every call that talks to the bank and are
/// never stored.
///
/// # Examples
///
/// ```
/// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
/// use kontofux_fints_banking::blocking::Bank;
/// use kontofux_fints_banking::{Period, Step};
///
/// # let mock = MockBank::new(Scenario::new());
/// # let (setup, transport) = (mock.setup(), mock.clone());
/// # let credentials = fixtures::credentials();
/// let mut bank = Bank::builder(setup, transport).build();
/// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
/// if let Step::Done(_) = bank.synchronize(&credentials)? {
///     let method = bank.tan_methods()[0].id();
///     bank.select_tan_method(method)?;
/// }
/// bank.login(&credentials)?;
/// let account = bank.known_accounts()[0].clone();
/// let transactions = bank.transactions(&credentials, &account, Period::all())?;
/// bank.logout(&credentials)?;
/// # Ok::<(), kontofux_fints_banking::Error>(())
/// ```
pub struct Bank<T, S = MemoryStore> {
    access: Access<T, S>,
    facade: Facade,
}

impl<T> Bank<T, MemoryStore> {
    /// Starts a bank access from its configuration and a transport (the
    /// HTTPS transport of `kontofux-fints-http`, or the application's own).
    /// Without [`BankBuilder::state`] or a store, the access starts
    /// unsynchronised.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::Setup;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let fresh = Bank::builder(mock.setup(), mock.clone()).build(); // a transport: HttpsTransport::new(&url)?
    /// assert!(fresh.tan_methods().is_empty(), "not synchronised yet");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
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
    fn drive<O: Request>(&mut self, credentials: &Credentials, start: Result<Start<O>, Error>) -> Stepped<O::Value, O> {
        let Start { need, plan, call } = start?;
        self.facade.admit(self.access.dialog_state(), need)?;
        plan.begin(&mut self.facade);
        self.run(credentials, plan, call)
    }

    /// Performs the calls of `plan` until it has its result: the only code
    /// of the blocking facade that is not shared.
    fn run<O: Request>(
        &mut self,
        credentials: &Credentials,
        mut plan: Plan<O>,
        mut call: Call<O>,
    ) -> Stepped<O::Value, O> {
        loop {
            let fed = self.perform(credentials, call);
            match plan::feed(&mut self.facade, plan, fed) {
                Next::Call(next_plan, next_call) => (plan, call) = (next_plan, next_call),
                Next::Return(result) => return result,
            }
        }
    }

    /// Performs one call on the access.
    fn perform<O: Request>(&mut self, credentials: &Credentials, call: Call<O>) -> Fed<O> {
        let access = &mut self.access;
        match call {
            Call::Open(adapt) => Fed::Stepped(adapt(access.open(credentials))),
            Call::Synchronize(adapt) => Fed::Stepped(adapt(access.synchronize(credentials))),
            Call::ListTanMedia(adapt) => Fed::Stepped(adapt(access.list_tan_media(credentials))),
            Call::Resynchronize => {
                Fed::Synchronized(access.synchronize(credentials).map(|step| step.into_done().is_ok()))
            }
            Call::Execute(op) => Fed::Stepped(access.execute(credentials, op)),
            Call::List(op) => Fed::Listed(access.execute(credentials, op)),
            Call::Recipients(op) => Fed::Recipients(access.execute(credentials, op)),
            Call::Manage(op) => Fed::Stepped(access.manage(credentials, op)),
            Call::Resume(resume) => Fed::Stepped(access.resume(credentials, resume)),
            Call::End(with) => Fed::Ended(access.end(with.as_ref().unwrap_or(credentials)), with),
        }
    }

    /// Continues the call that returned the challenge `resume` answers,
    /// whatever it was (the login included). The result is that of the
    /// original call: finished, or the next challenge.
    ///
    /// The protocol library's rules apply: a cancelled challenge ends as
    /// [`Error::Cancelled`] with nothing sent; an answer that could not be
    /// sent comes back as the same challenge
    /// ([`Challenge::not_sent`](crate::Challenge::not_sent)). A challenge
    /// loaded after a restart ([`Bank::pending_challenge`]) continues an
    /// order or a login; a reading call that spanned pages starts again.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`], nothing sent, for a challenge of
    /// [`Bank::execute`] (use [`Bank::resume_execute`]) or of a reading
    /// call loaded after a restart (discard it and read again); the errors
    /// of the call it continues.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBalance, MockBank, Scenario, Sca, Transaction}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Challenge, Step};
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let mock = MockBank::new(Scenario::new().balance(balance).sca(Transaction::Balance, Sca::Required));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let tan = || fixtures::tan();
    /// let mut step = bank.balance(&credentials, &account)?;
    /// let balances = loop {
    ///     match step {
    ///         Step::Done(reply) => break reply.into_value(),
    ///         Step::Challenge(Challenge::Tan(challenge)) => step = bank.resume(&credentials, challenge.answer(tan()))?,
    ///         Step::Challenge(other) => step = bank.resume(&credentials, other.cancel())?,
    ///     }
    /// };
    /// # let _ = balances;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn resume<O: Request>(&mut self, credentials: &Credentials, resume: Resume<O>) -> Stepped<O::Value, O> {
        let plan = self.facade.suspended_plan::<O>(self.access.dialog_state())?;
        self.run(credentials, plan, Call::Resume(resume))
    }

    /// Runs any operation of the protocol library in the facade's dialog:
    /// what the facade has no call of its own for (the orders of a depot, TAN
    /// media management; `op::Custom` of the core with its feature
    /// `unstable-protocol`, which semver does not cover). The record of
    /// orders and the store work as for every call.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`] without a login and [`Error::Busy`] while a
    /// challenge waits, nothing sent; the errors of the operation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBalance, MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::ops::Balance;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let mock = MockBank::new(Scenario::new().balance(balance));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let step = bank.execute(&credentials, Balance::of(&account))?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn execute<O: kontofux_fints::op::Operation>(
        &mut self,
        credentials: &Credentials,
        op: O,
    ) -> Result<Step<kontofux_fints::feedback::Reply<O::Output>, O>, Error> {
        self.facade.admit(self.access.dialog_state(), plan::Need::Open)?;
        let result: Outcome<O::Output, O> = self.access.execute(credentials, op);
        self.facade.raw(result)
    }

    /// Continues an operation of [`Bank::execute`] with the answer to its
    /// challenge.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`], nothing sent, while a call of the facade itself
    /// waits (use [`Bank::resume`]); the errors of the operation.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBalance, MockBank, Scenario, Sca, Transaction}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Challenge, Step, ops::Balance};
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let mock = MockBank::new(Scenario::new().balance(balance).sca(Transaction::Balance, Sca::Required));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Challenge(Challenge::Tan(challenge)) = bank.execute(&credentials, Balance::of(&account))? {
    ///     let done = bank.resume_execute(&credentials, challenge.answer(fixtures::tan()))?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn resume_execute<O: kontofux_fints::op::Operation>(
        &mut self,
        credentials: &Credentials,
        resume: Resume<O>,
    ) -> Result<Step<kontofux_fints::feedback::Reply<O::Output>, O>, Error> {
        self.facade.resume_raw(self.access.dialog_state())?;
        let result: Outcome<O::Output, O> = self.access.resume(credentials, resume);
        self.facade.raw(result)
    }
}

impl<T, S> std::fmt::Debug for Bank<T, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bank").field("access", &self.access).finish_non_exhaustive()
    }
}
