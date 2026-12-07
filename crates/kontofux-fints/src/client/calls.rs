//! The calls of the async driver that talk to the bank: the dialog of the
//! access, the calls that run a dialog of their own, and the loop that
//! performs their effects.

use super::{Access, Pages, Store, Transport};
use crate::dialog::{Login, Operation, Paged, SyncSummary, Synchronize, TanMedia, TanMedium};
use crate::driver::{Next, calls};
use crate::error::Error;
use crate::feedback::Reply;
use crate::op::PageCursor;
use crate::sca::{Resume, Step};
use crate::security::Credentials;

/// What a call that may need the user returns.
type Outcome<V, O> = Result<Step<Reply<V>, O>, Error>;

impl<T: Transport, S: Store> Access<T, S> {
    /// Performs the effects of a call until it has its result: the only
    /// code of the async driver that is not shared. A future dropped while
    /// it awaits leaves the machine as the module documentation describes.
    pub(super) async fn run<R>(&mut self, mut next: Next<'_, R>) -> R {
        loop {
            next = match next {
                Next::Ready(result) => return result,
                Next::Send(request, then) => {
                    let answer = match self.machine.cancel.is_cancelled() {
                        true => Err(crate::cancel::refused()),
                        false => self.transport.round_trip(request.bytes()).await,
                    };
                    then(&mut self.machine, request, answer)
                }
                Next::Persist(write, then) => {
                    let done = self
                        .store
                        .replace(self.machine.access(), write.expected(), write.record(), write.durability())
                        .await;
                    then(&mut self.machine, write, done)
                }
            };
        }
    }

    /// Fetches the bank parameter data in an anonymous dialog and ends it.
    ///
    /// As [`blocking::Access::fetch_bank_parameters`](crate::blocking::Access::fetch_bank_parameters), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while the access has a dialog; the errors of the exchange otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    ///
    /// let reply = access.fetch_bank_parameters().await?;
    /// assert!(access.state().bank().is_some());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn fetch_bank_parameters(&mut self) -> Result<Reply<()>, Error> {
        let next = calls::fetch_bank_parameters(&mut self.machine);
        self.run(next).await
    }

    /// Synchronises the access in a dialog of its own: obtains the system
    /// id, the bank and user parameter data and the TAN methods allowed for
    /// the user, and ends the dialog.
    ///
    /// As [`blocking::Access::synchronize`](crate::blocking::Access::synchronize), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while the access has a dialog; the bank's refusals ([`Error::WrongPin`],
    /// [`Error::AccessLocked`], …) otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    ///
    /// match access.synchronize(&credentials).await? {
    ///     Step::Done(summary) => println!("{:?}", summary.value()),
    ///     // The bank wants a TAN: answer the challenge with `access.resume`.
    ///     Step::Challenge(_challenge) => {}
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn synchronize(&mut self, credentials: &Credentials) -> Outcome<SyncSummary, Synchronize> {
        let next = calls::synchronize(&mut self.machine, credentials);
        self.run(next).await
    }

    /// Lists the user's TAN media in a dialog of its own and ends it.
    ///
    /// As [`blocking::Access::list_tan_media`](crate::blocking::Access::list_tan_media), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Setup`] before any I/O without a synchronised access and a chosen TAN method;
    /// [`Error::Busy`] while the access has a dialog.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    ///
    /// let Step::Done(media) = access.list_tan_media(&credentials).await? else { return Ok(()) };
    /// for medium in media.value() {
    ///     println!("{medium:?}");
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn list_tan_media(&mut self, credentials: &Credentials) -> Outcome<Vec<TanMedium>, TanMedia> {
        let next = calls::list_tan_media(&mut self.machine, credentials);
        self.run(next).await
    }

    /// Runs `op` alone in a dialog of its own and ends that dialog: a
    /// PIN/TAN management transaction that the bank must admit without
    /// strong customer authentication [PINTAN B.4.3.1]
    /// (`Dialog::open_for` of the engine): a forced or
    /// first PIN change ([`ChangePin`](crate::op::ChangePin), return code
    /// 3916), locking the access ([`LockPin`](crate::op::LockPin)), lifting
    /// a PIN lock ([`UnlockPin`](crate::op::UnlockPin)), synchronising a TAN
    /// generator ([`SynchronizeTanGenerator`](crate::op::SynchronizeTanGenerator)).
    ///
    /// As [`blocking::Access::manage`](crate::blocking::Access::manage), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`NotOffered::AuthenticationRequired`](crate::error::NotOffered::AuthenticationRequired)
    /// when the bank demands strong customer authentication for the initialisation itself (run the
    /// transaction with [`Access::execute`] then); [`Error::OrdersUnsettled`] before any I/O when
    /// the record is full; [`Error::Busy`] while the access has a dialog.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    ///
    /// use kontofux_fints::op::ChangePin;
    ///
    /// let new_pin = fixtures::new_pin();
    /// let step = access.manage(&credentials, ChangePin::new(&new_pin)).await?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Outcome<O::Output, O> {
        let next = calls::manage(&mut self.machine, credentials, op);
        self.run(next).await
    }

    /// Opens the dialog of the access with the TAN method chosen in the
    /// state. The reply holds what the bank said: its return codes,
    /// accepted deviations and the compatibility rules in effect.
    ///
    /// As [`blocking::Access::open`](crate::blocking::Access::open), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// Before any I/O: [`Error::Setup`] if the access was never synchronised or a required choice
    /// is missing, [`Error::Busy`] while the access has a dialog. Then the bank's refusals
    /// ([`Error::WrongPin`], [`Error::AccessLocked`], [`Error::NewLoginData`], …).
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    ///
    /// let Step::Done(login) = access.open(&credentials).await? else { return Ok(()) };
    /// for message in login.bank_messages() {
    ///     println!("{}", message.text());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn open(&mut self, credentials: &Credentials) -> Outcome<(), Login> {
        let next = calls::open(&mut self.machine, credentials);
        self.run(next).await
    }

    /// Runs one operation in the open dialog.
    ///
    /// As [`blocking::Access::execute`](crate::blocking::Access::execute), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// Before any I/O: [`Error::Busy`] without an open dialog, [`Error::OrdersUnsettled`] for an
    /// order while the record is full, [`Error::NotOffered`] and [`Error::Invalid`] for a request
    /// the bank or the protocol does not take. Then the errors of the exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials).await? else { unreachable!() };
    ///
    /// use kontofux_fints::op::Balance;
    ///
    /// let Step::Done(balances) = access.execute(&credentials, Balance::of(fixtures::account())).await? else { return Ok(()) };
    /// println!("{:?}", balances.value());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Outcome<O::Output, O> {
        let next = calls::execute(&mut self.machine, credentials, op);
        self.run(next).await
    }

    /// Answers a challenge, whichever call returned it, in this process or,
    /// with a challenge loaded from bytes or from
    /// [`Access::pending_challenge`], after a restart. The result is that of
    /// the suspended call: for an operation as for [`Access::execute`], for
    /// a login as for [`Access::open`]. A call with a dialog of its own ends
    /// that dialog once the operation is done.
    ///
    /// As [`blocking::Access::resume`](crate::blocking::Access::resume), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// Before any I/O: [`Error::WrongAccess`] for a challenge of another access; [`Error::Busy`]
    /// for a challenge that is not the one the access waits for, or one from bytes while the access
    /// has a dialog.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials).await? else { unreachable!() };
    ///
    /// use kontofux_fints::op::CreditTransfer;
    /// use kontofux_fints::sca::Challenge;
    ///
    /// let transfer = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "RENT-2026-12"));
    /// let mut step = access.execute(&credentials, transfer).await?;
    /// let receipt = loop {
    ///     step = match step {
    ///         Step::Done(receipt) => break receipt,
    ///         Step::Challenge(Challenge::Tan(challenge)) => {
    ///             access.resume(&credentials, challenge.answer(fixtures::tan())).await?
    ///         }
    ///         Step::Challenge(other) => access.resume(&credentials, other.cancel()).await?,
    ///     };
    /// };
    /// println!("{:?}", receipt.value());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn resume<O: Operation>(
        &mut self,
        credentials: &Credentials,
        resume: Resume<O>,
    ) -> Outcome<O::Output, O> {
        let next = calls::resume(&mut self.machine, credentials, resume);
        self.run(next).await
    }

    /// Runs a paged operation page by page in the open dialog ([`Pages`]).
    ///
    /// As [`blocking::Access::pages`](crate::blocking::Access::pages), awaiting transport and store.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials).await? else { unreachable!() };
    ///
    /// use kontofux_fints::op::Statement;
    ///
    /// let mut pages = access.pages(&credentials, Statement::of(fixtures::account()));
    /// while let Some(page) = pages.next().await {
    ///     let Step::Done(page) = page? else { break };
    ///     println!("{:?}", page.value());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn pages<'a, O: Paged>(&'a mut self, credentials: &'a Credentials, op: O) -> Pages<'a, T, O, S> {
        let cursor = PageCursor::new(op, self.machine.setup.limits().max_pages);
        Pages { access: self, credentials, cursor }
    }

    /// Ends the dialog of the access and returns what the bank said. Without
    /// a dialog nothing is sent and the reply is empty. The dialog is gone
    /// in every case, also when the end message could not be sent: the bank
    /// then times it out.
    ///
    /// As [`blocking::Access::end`](crate::blocking::Access::end), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while a challenge holds the dialog (answer or cancel it first); the errors
    /// of the exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// # kontofux_fints_testkit::executor::block_on(async {
    /// # use kontofux_fints::client::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials).await? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials).await? else { unreachable!() };
    ///
    /// let reply = access.end(&credentials).await?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        let next = calls::end(&mut self.machine, credentials);
        self.run(next).await
    }
}
