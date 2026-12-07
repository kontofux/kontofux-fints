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
    /// As [`blocking::Access::orders_in_doubt`](crate::blocking::Access::orders_in_doubt), awaiting transport and store.
    pub fn orders_in_doubt(&self) -> &[Intent] {
        self.machine.orders_in_doubt()
    }

    /// The orders the bank accepted that the application has not
    /// acknowledged yet, oldest first.
    ///
    /// As [`blocking::Access::accepted_orders`](crate::blocking::Access::accepted_orders), awaiting transport and store.
    pub fn accepted_orders(&self) -> &[Intent] {
        self.machine.accepted_orders()
    }

    /// The challenge a previous call, possibly of a previous process, left
    /// unanswered, as the record has it. Downcast it
    /// ([`AnyChallenge::downcast`]) and [`Access::resume`] it, or drop it
    /// with [`Access::discard_challenge`]. It leaves the record by itself
    /// when it is answered.
    ///
    /// As [`blocking::Access::pending_challenge`](crate::blocking::Access::pending_challenge), awaiting transport and store.
    pub fn pending_challenge(&self) -> Option<AnyChallenge> {
        self.machine.pending_challenge()
    }

    /// The pending challenge of the stored record that could not be read
    /// when the access was loaded, if there was one. Its order, if it
    /// suspended one, is listed in [`Access::orders_in_doubt`].
    ///
    /// As [`blocking::Access::damaged_challenge`](crate::blocking::Access::damaged_challenge), awaiting transport and store.
    pub fn damaged_challenge(&self) -> Option<&DamagedChallenge> {
        self.machine.damaged_challenge()
    }

    /// Why the store is behind what the access knows, if a write after an
    /// answer of the bank failed and none has succeeded since. The access
    /// keeps working from memory; [`Access::save`] tries again.
    ///
    /// As [`blocking::Access::unsaved`](crate::blocking::Access::unsaved), awaiting transport and store.
    pub fn unsaved(&self) -> Option<&store::Error> {
        self.machine.unsaved()
    }
}

impl<T: Transport, S: Store> Access<T, S> {
    /// Brings the store up to date now: after a choice on the state, or
    /// after [`Access::unsaved`] reported a failure.
    ///
    /// As [`blocking::Access::save`](crate::blocking::Access::save), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the store refused the write.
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
    /// access.save().await?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn save(&mut self) -> Result<(), Error> {
        let next = calls::save(&mut self.machine);
        self.run(next).await
    }

    /// Removes an order in doubt from the record, once the user has found
    /// out what became of it. Returns whether it was there.
    ///
    /// As [`blocking::Access::resolve`](crate::blocking::Access::resolve), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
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
    /// for id in access.orders_in_doubt().iter().map(|order| order.id()).collect::<Vec<_>>() {
    ///     // … after the user checked the order with the bank:
    ///     access.resolve(id).await?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
        let next = calls::resolve(&mut self.machine, id);
        self.run(next).await
    }

    /// Removes an accepted order from the record, once the application has
    /// taken note of it (stored the result in its own data). Returns whether
    /// it was there.
    ///
    /// As [`blocking::Access::acknowledge`](crate::blocking::Access::acknowledge), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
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
    /// for id in access.accepted_orders().iter().map(|order| order.id()).collect::<Vec<_>>() {
    ///     // … after the application took note of the order:
    ///     access.acknowledge(id).await?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
        let next = calls::acknowledge(&mut self.machine, id);
        self.run(next).await
    }

    /// Removes the pending challenge from the record without answering it.
    ///
    /// As [`blocking::Access::discard_challenge`](crate::blocking::Access::discard_challenge), awaiting transport and store.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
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
    /// if access.pending_challenge().is_some() {
    ///     // The user gave up on the order the challenge holds.
    ///     access.discard_challenge().await?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub async fn discard_challenge(&mut self) -> Result<bool, Error> {
        let next = calls::discard_challenge(&mut self.machine);
        self.run(next).await
    }
}
