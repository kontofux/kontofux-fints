//! The record of the access: orders accepted or in doubt, the pending
//! challenge, and the store.

use kontofux_fints::blocking::{Store, Transport};
use kontofux_fints::outcome::{Intent, IntentId};
use kontofux_fints::sca::AnyChallenge;

use super::Bank;
use crate::error::Error;

impl<T: Transport, S: Store> Bank<T, S> {
    /// Removes an accepted order from the record once the application has
    /// stored its result ([`Reply::intent`](crate::Reply::intent) of the
    /// receipt). Returns whether it was there. No I/O to the bank.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let store_receipt = |_: &kontofux_fints_banking::Intent| ();
    /// let accepted: Vec<_> = bank.accepted_orders().iter().map(|order| order.id()).collect();
    /// for order in bank.accepted_orders() {
    ///     store_receipt(order);
    /// }
    /// for id in accepted {
    ///     bank.acknowledge(id)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
        Ok(self.access.acknowledge(id)?)
    }

    /// Removes an order in doubt from the record once the user has found
    /// out what became of it. Returns whether it was there.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let user_checked = |_: &kontofux_fints_banking::Intent| true;
    /// let checked: Vec<_> = bank.orders_in_doubt().iter().filter(|order| user_checked(order)).map(|order| order.id()).collect();
    /// for id in checked {
    ///     bank.resolve(id)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
        Ok(self.access.resolve(id)?)
    }

    /// Removes the pending challenge from the record without answering it.
    /// A decoupled approval may have been given all the same: its order
    /// becomes an order in doubt. Returns whether there was one.
    ///
    /// # Errors
    ///
    /// [`Error::Store`]: nothing changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// if bank.pending_challenge().is_some() {
    ///     bank.discard_challenge()?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn discard_challenge(&mut self) -> Result<bool, Error> {
        Ok(self.access.discard_challenge()?)
    }

    /// Writes the state to the store now: after a choice (TAN method,
    /// medium), or after [`Bank::unsaved`] reported a failure.
    ///
    /// # Errors
    ///
    /// [`Error::Store`] if the store refused the write.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// bank.save()?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn save(&mut self) -> Result<(), Error> {
        Ok(self.access.save()?)
    }
}
impl<T, S> Bank<T, S> {
    /// The orders the bank accepted that the application has not
    /// acknowledged yet, oldest first: kept across restarts with a store,
    /// never dropped. Acknowledge each with [`Bank::acknowledge`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// for order in bank.accepted_orders() {
    ///     println!("accepted: {:?} at {}", order.reference(), order.recorded_at());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn accepted_orders(&self) -> &[Intent] {
        self.access.accepted_orders()
    }

    /// The orders whose outcome is not known, oldest first. **Never send
    /// such an order again without the user having checked the account**;
    /// then remove it with [`Bank::resolve`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// for order in bank.orders_in_doubt() {
    ///     println!("check the account: {:?} may or may not have been executed", order.reference());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn orders_in_doubt(&self) -> &[Intent] {
        self.access.orders_in_doubt()
    }

    /// The challenge a previous call, possibly of a previous process, left
    /// unanswered. Downcast it ([`AnyChallenge::downcast`]) and
    /// [`Bank::resume`] it, or drop it with [`Bank::discard_challenge`].
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Challenge, ops::CreditTransfer};
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// if let Some(pending) = bank.pending_challenge() {
    ///     if let Ok(Challenge::Decoupled(approval)) = pending.downcast::<CreditTransfer>() {
    ///         bank.resume(&credentials, approval.poll())?;
    ///     }
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn pending_challenge(&self) -> Option<AnyChallenge> {
        self.access.pending_challenge()
    }

    /// Why the store is behind the access, if a write after an answer of
    /// the bank failed: [`Bank::save`] tries again.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// if bank.unsaved().is_some() {
    ///     bank.save()?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn unsaved(&self) -> Option<&kontofux_fints::store::Error> {
        self.access.unsaved()
    }
}
