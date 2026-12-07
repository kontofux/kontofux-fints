//! The async twin of [`crate::blocking`]'s record: the same calls with `async`.

use kontofux_fints::client::{Store, Transport};
use kontofux_fints::outcome::{Intent, IntentId};
use kontofux_fints::sca::AnyChallenge;

use super::Bank;
use crate::error::Error;

impl<T: Transport, S: Store> Bank<T, S> {
    /// The async twin of [`blocking::Bank::acknowledge`](crate::blocking::Bank::acknowledge).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
        Ok(self.access.acknowledge(id).await?)
    }

    /// The async twin of [`blocking::Bank::resolve`](crate::blocking::Bank::resolve).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
        Ok(self.access.resolve(id).await?)
    }

    /// The async twin of [`blocking::Bank::discard_challenge`](crate::blocking::Bank::discard_challenge).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn discard_challenge(&mut self) -> Result<bool, Error> {
        Ok(self.access.discard_challenge().await?)
    }

    /// The async twin of [`blocking::Bank::save`](crate::blocking::Bank::save).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn save(&mut self) -> Result<(), Error> {
        Ok(self.access.save().await?)
    }
}
impl<T, S> Bank<T, S> {
    /// The async twin of [`blocking::Bank::accepted_orders`](crate::blocking::Bank::accepted_orders).
    pub fn accepted_orders(&self) -> &[Intent] {
        self.access.accepted_orders()
    }

    /// The async twin of [`blocking::Bank::orders_in_doubt`](crate::blocking::Bank::orders_in_doubt).
    pub fn orders_in_doubt(&self) -> &[Intent] {
        self.access.orders_in_doubt()
    }

    /// The async twin of [`blocking::Bank::pending_challenge`](crate::blocking::Bank::pending_challenge).
    pub fn pending_challenge(&self) -> Option<AnyChallenge> {
        self.access.pending_challenge()
    }

    /// The async twin of [`blocking::Bank::unsaved`](crate::blocking::Bank::unsaved).
    pub fn unsaved(&self) -> Option<&kontofux_fints::store::Error> {
        self.access.unsaved()
    }
}
