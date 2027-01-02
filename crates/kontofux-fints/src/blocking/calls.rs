//! The calls of the blocking driver that talk to the bank: the dialog of the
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
    /// code of the blocking driver that is not shared.
    pub(super) fn run<R>(&mut self, mut next: Next<'_, R>) -> R {
        loop {
            next = match next {
                Next::Ready(result) => return result,
                Next::Send(request, then) => {
                    let answer = self.transport.round_trip_cancellable(request.bytes(), &self.machine.cancel);
                    then(&mut self.machine, request, answer)
                }
                Next::Persist(write, then) => {
                    let done =
                        self.store.replace(self.machine.access(), write.expected(), write.record(), write.durability());
                    then(&mut self.machine, write, done)
                }
            };
        }
    }

    /// Fetches the bank parameter data in an anonymous dialog and ends it.
    ///
    /// Optional: a synchronisation fetches the parameter data too, and many
    /// banks refuse anonymous dialogs ([`Error::Rejected`]). If only ending
    /// the dialog fails, the reply carries a
    /// [`Diagnostic::DialogEnd`](crate::feedback::Diagnostic::DialogEnd).
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while the access has a dialog; the errors of the
    /// exchange otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    ///
    /// let reply = access.fetch_bank_parameters()?;
    /// assert!(access.state().bank().is_some());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn fetch_bank_parameters(&mut self) -> Result<Reply<()>, Error> {
        let next = calls::fetch_bank_parameters(&mut self.machine);
        self.run(next)
    }

    /// Synchronises the access in a dialog of its own: obtains the system
    /// id, the bank and user parameter data and the TAN methods allowed for
    /// the user, and ends the dialog.
    ///
    /// This is the first call of a first-time setup. If the bank demands
    /// strong customer authentication, the result is a challenge; answer it
    /// with [`Access::resume`], which ends the dialog too. If only ending the
    /// dialog fails, the reply carries a
    /// [`Diagnostic::DialogEnd`](crate::feedback::Diagnostic::DialogEnd).
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while the access has a dialog; the bank's refusals
    /// ([`Error::WrongPin`], [`Error::AccessLocked`], …) otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    ///
    /// match access.synchronize(&credentials)? {
    ///     Step::Done(summary) => println!("{:?}", summary.value()),
    ///     // The bank wants a TAN: answer the challenge with `access.resume`.
    ///     Step::Challenge(_challenge) => {}
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn synchronize(&mut self, credentials: &Credentials) -> Outcome<SyncSummary, Synchronize> {
        let next = calls::synchronize(&mut self.machine, credentials);
        self.run(next)
    }

    /// Lists the user's TAN media in a dialog of its own and ends it.
    ///
    /// This is how the name of a TAN medium is found out while
    /// [`AccessState::tan_medium_required`](crate::state::AccessState::tan_medium_required) still keeps [`Access::open`] from
    /// working (PINTAN B.4.3.1.3). A challenge is answered with
    /// [`Access::resume`], which ends the dialog too.
    ///
    /// # Errors
    ///
    /// [`Error::Setup`] before any I/O without a synchronised access and a
    /// chosen TAN method; [`Error::Busy`] while the access has a dialog.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    ///
    /// let Step::Done(media) = access.list_tan_media(&credentials)? else { return Ok(()) };
    /// for medium in media.value() {
    ///     println!("{medium:?}");
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn list_tan_media(&mut self, credentials: &Credentials) -> Outcome<Vec<TanMedium>, TanMedia> {
        let next = calls::list_tan_media(&mut self.machine, credentials);
        self.run(next)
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
    /// A challenge is answered with [`Access::resume`], which ends the
    /// dialog too; after a PIN change with the new PIN the operation
    /// carries (in this process; after a restart the dialog is left to time
    /// out, because the old PIN would count as a wrong one).
    ///
    /// # Errors
    ///
    /// [`NotOffered::AuthenticationRequired`](crate::error::NotOffered::AuthenticationRequired)
    /// when the bank demands strong customer authentication for the
    /// initialisation itself (run the transaction with [`Access::execute`]
    /// then); [`Error::OrdersUnsettled`] before any I/O when the record is
    /// full; [`Error::Busy`] while the access has a dialog.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    ///
    /// use kontofux_fints::op::ChangePin;
    ///
    /// let new_pin = fixtures::new_pin();
    /// let step = access.manage(&credentials, ChangePin::new(&new_pin))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Outcome<O::Output, O> {
        let next = calls::manage(&mut self.machine, credentials, op);
        self.run(next)
    }

    /// Opens the dialog of the access with the TAN method chosen in the
    /// state. The reply holds what the bank said: its return codes,
    /// accepted deviations and the compatibility rules in effect.
    ///
    /// If the bank demands strong customer authentication for the login,
    /// the result is a challenge; [`Access::resume`] completes the login.
    ///
    /// # Errors
    ///
    /// Before any I/O: [`Error::Setup`] if the access was never synchronised
    /// or a required choice is missing, [`Error::Busy`] while the access has
    /// a dialog. Then the bank's refusals ([`Error::WrongPin`],
    /// [`Error::AccessLocked`], [`Error::NewLoginData`], …).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    ///
    /// let Step::Done(login) = access.open(&credentials)? else { return Ok(()) };
    /// for message in login.bank_messages() {
    ///     println!("{}", message.text());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn open(&mut self, credentials: &Credentials) -> Outcome<(), Login> {
        let next = calls::open(&mut self.machine, credentials);
        self.run(next)
    }

    /// Runs one operation in the open dialog.
    ///
    /// - `Ok(Step::Done(reply))`: executed; the reply carries every return
    ///   code of the bank. An order is listed in [`Access::accepted_orders`].
    /// - `Ok(Step::Challenge(_))`: the user must act; the dialog waits inside
    ///   the challenge for [`Access::resume`].
    /// - `Err(_)`: [`Error::order_fate`] says what became of an order
    ///   ([`crate::outcome::order_outcome`]); [`Error::dialog`] whether the
    ///   dialog is still open ([`Access::dialog_state`]). A dialog an error
    ///   left open at the bank is ended first.
    ///
    /// A request that never left the machine ([`Error::Transport`] with
    /// [`Delivery::NotSent`](crate::transport::Delivery::NotSent), or
    /// [`Error::Store`] when the intent of an order could not be written)
    /// leaves the dialog open and the message number unconsumed: make the
    /// call again.
    ///
    /// # Errors
    ///
    /// Before any I/O: [`Error::Busy`] without an open dialog,
    /// [`Error::OrdersUnsettled`] for an order while the record is full,
    /// [`Error::NotOffered`] and [`Error::Invalid`] for a request the bank
    /// or the protocol does not take. Then the errors of the exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials)? else { unreachable!() };
    ///
    /// use kontofux_fints::op::Balance;
    ///
    /// let Step::Done(balances) = access.execute(&credentials, Balance::of(fixtures::account()))? else { return Ok(()) };
    /// println!("{:?}", balances.value());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Outcome<O::Output, O> {
        let next = calls::execute(&mut self.machine, credentials, op);
        self.run(next)
    }

    /// Answers a challenge, whichever call returned it, in this process or,
    /// with a challenge loaded from bytes or from
    /// [`Access::pending_challenge`], after a restart. The result is that of
    /// the suspended call: for an operation as for [`Access::execute`], for
    /// a login as for [`Access::open`]. A call with a dialog of its own ends
    /// that dialog once the operation is done.
    ///
    /// A cancelled challenge sends nothing: the result is
    /// [`Error::Cancelled`]; the dialog stays open unless it was being
    /// opened or is one of its own call. A cancelled decoupled approval of
    /// an order is [`Error::InDoubt`] instead
    /// ([`DoubtReason::ChallengeDropped`](crate::error::DoubtReason::ChallengeDropped)),
    /// listed in [`Access::orders_in_doubt`]. An answer that
    /// cannot be sent (refused before sending, or not delivered) is not
    /// lost: the result is `Ok(Step::Challenge(_))` with the same
    /// challenge, whose
    /// [`Challenge::not_sent`](crate::sca::Challenge::not_sent) says why.
    ///
    /// If the bank no longer knows the dialog of the challenge, and says
    /// nothing else, the same answer is given in a new dialog where the bank
    /// allows the steps of an order in different dialogs (PINTAN B.1);
    /// otherwise the result is [`Error::DialogGone`] (nothing was
    /// authorised) or, for a status request and for the TAN of a PIN change
    /// or a lock, [`Error::InDoubt`].
    ///
    /// # Errors
    ///
    /// Before any I/O: [`Error::WrongAccess`] for a challenge of another
    /// access; [`Error::Busy`] for a challenge that is not the one the
    /// access waits for, or one from bytes while the access has a dialog.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials)? else { unreachable!() };
    ///
    /// use kontofux_fints::op::CreditTransfer;
    /// use kontofux_fints::sca::Challenge;
    ///
    /// let transfer = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "RENT-2026-12"));
    /// let mut step = access.execute(&credentials, transfer)?;
    /// let receipt = loop {
    ///     step = match step {
    ///         Step::Done(receipt) => break receipt,
    ///         Step::Challenge(Challenge::Tan(challenge)) => {
    ///             access.resume(&credentials, challenge.answer(fixtures::tan()))?
    ///         }
    ///         Step::Challenge(other) => access.resume(&credentials, other.cancel())?,
    ///     };
    /// };
    /// println!("{:?}", receipt.value());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn resume<O: Operation>(&mut self, credentials: &Credentials, resume: Resume<O>) -> Outcome<O::Output, O> {
        let next = calls::resume(&mut self.machine, credentials, resume);
        self.run(next)
    }

    /// Runs a paged operation page by page in the open dialog ([`Pages`]).
    ///
    /// The bank decides where a response is cut; each page is an ordinary
    /// reply. The number of requests is bounded by
    /// [`Limits::max_pages`](crate::limits::Limits::max_pages).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials)? else { unreachable!() };
    ///
    /// use kontofux_fints::op::Statement;
    ///
    /// let mut pages = access.pages(&credentials, Statement::of(fixtures::account()));
    /// while let Some(page) = pages.next() {
    ///     let Step::Done(page) = page? else { break };
    ///     println!("{:?}", page.value());
    /// }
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
    /// # Errors
    ///
    /// [`Error::Busy`] while a challenge holds the dialog (answer or cancel
    /// it first); the errors of the exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{{MockBalance, MockBank, MockStatement, Scenario}};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let bank = MockBank::new(Scenario::new().balance(balance).statement(MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(2))));
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank.clone()).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let Step::Done(_) = access.synchronize(&credentials)? else { unreachable!() };
    /// # let Step::Done(_) = access.open(&credentials)? else { unreachable!() };
    ///
    /// let reply = access.end(&credentials)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        let next = calls::end(&mut self.machine, credentials);
        self.run(next)
    }
}
