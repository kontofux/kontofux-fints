//! The record of the access: the orders the application must settle, the
//! pending challenge, and the calls on the record that need no bank.

use super::{Access, Store, Transport};
use crate::driver::calls;
use crate::error::Error;
use crate::journal::DamagedChallenge;
use crate::outcome::{Intent, IntentId};
use crate::sca::AnyChallenge;
use crate::store;

impl<T, S> Access<T, S> {
    /// The orders whose outcome is not known, oldest first: a request that
    /// may have executed one was sent, or was about to be sent, and no
    /// definite answer arrived ([`Intent::doubt`] says why). Filled after
    /// [`Error::InDoubt`], after a cancelled or given-up decoupled approval,
    /// and from the store when the access is loaded.
    ///
    /// **Never send such an order again without the user having checked the
    /// account.** Then remove it with [`Access::resolve`].
    pub fn orders_in_doubt(&self) -> &[Intent] {
        self.machine.orders_in_doubt()
    }

    /// The orders the bank accepted that the application has not
    /// acknowledged yet, oldest first.
    ///
    /// The acceptance is recorded in the same write that takes the order out
    /// of [`Access::orders_in_doubt`], before the call returns the receipt:
    /// if the process ends before the application's own bookkeeping, the
    /// next run still finds the order here, under the reference the
    /// application gave it ([`Intent::reference`]). Call
    /// [`Access::acknowledge`] once the application has stored the result.
    /// The record never drops an order; once it holds
    /// [`Limits::max_order_records`](crate::limits::Limits::max_order_records)
    /// accepted and uncertain orders together, a new order is refused with
    /// [`Error::OrdersUnsettled`] before anything is sent.
    pub fn accepted_orders(&self) -> &[Intent] {
        self.machine.accepted_orders()
    }

    /// The challenge a previous call, possibly of a previous process, left
    /// unanswered, as the record has it. Downcast it
    /// ([`AnyChallenge::downcast`]) and [`Access::resume`] it, or drop it
    /// with [`Access::discard_challenge`]. It leaves the record by itself
    /// when it is answered.
    pub fn pending_challenge(&self) -> Option<AnyChallenge> {
        self.machine.pending_challenge()
    }

    /// The pending challenge of the stored record that could not be read
    /// when the access was loaded, if there was one. Its order, if it
    /// suspended one, is listed in [`Access::orders_in_doubt`].
    pub fn damaged_challenge(&self) -> Option<&DamagedChallenge> {
        self.machine.damaged_challenge()
    }

    /// Why the store is behind what the access knows, if a write after an
    /// answer of the bank failed and none has succeeded since. The access
    /// keeps working from memory; [`Access::save`] tries again.
    pub fn unsaved(&self) -> Option<&store::Error> {
        self.machine.unsaved()
    }
}

impl<T: Transport, S: Store> Access<T, S> {
    /// Brings the store up to date now: after a choice on the state, or
    /// after [`Access::unsaved`] reported a failure.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the store refused the write.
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
    /// access.save()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn save(&mut self) -> Result<(), Error> {
        let next = calls::save(&mut self.machine);
        self.run(next)
    }

    /// Removes an order in doubt from the record, once the user has found
    /// out what became of it. Returns whether it was there.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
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
    /// for id in access.orders_in_doubt().iter().map(|order| order.id()).collect::<Vec<_>>() {
    ///     // … after the user checked the order with the bank:
    ///     access.resolve(id)?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
        let next = calls::resolve(&mut self.machine, id);
        self.run(next)
    }

    /// Removes an accepted order from the record, once the application has
    /// taken note of it (stored the result in its own data). Returns whether
    /// it was there.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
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
    /// for id in access.accepted_orders().iter().map(|order| order.id()).collect::<Vec<_>>() {
    ///     // … after the application took note of the order:
    ///     access.acknowledge(id)?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
        let next = calls::acknowledge(&mut self.machine, id);
        self.run(next)
    }

    /// Removes the pending challenge from the record without answering it.
    /// Returns whether there was one.
    ///
    /// A TAN or payee challenge was never answered, so its order is not
    /// authorised and therefore not executed. A **decoupled approval** may
    /// have been given on the other device all the same, and whether a bank
    /// executes on the approval alone is not specified (PINTAN B.4.2.2): its
    /// order becomes an order in doubt ([`Access::orders_in_doubt`],
    /// [`DoubtReason::ChallengeDropped`](crate::outcome::DoubtReason::ChallengeDropped)).
    /// Poll it instead where you can.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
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
    /// if access.pending_challenge().is_some() {
    ///     // The user gave up on the order the challenge holds.
    ///     access.discard_challenge()?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn discard_challenge(&mut self) -> Result<bool, Error> {
        let next = calls::discard_challenge(&mut self.machine);
        self.run(next)
    }
}
