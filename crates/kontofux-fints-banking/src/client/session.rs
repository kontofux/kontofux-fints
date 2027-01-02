//! The async twin of [`crate::blocking`]'s session: the same calls with `async`.

use kontofux_fints::client::{Store, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{ChangePin, LockPin, Login, SyncSummary, Synchronize, TanMedia, TanMedium, UnlockPin};
use kontofux_fints::sca::Credentials;
use kontofux_fints::types::Pin;

use super::{Bank, Stepped};
use crate::error::Error;
use crate::plan::Need;
use crate::session;

impl<T: Transport, S: Store> Bank<T, S> {
    /// The async twin of [`blocking::Bank::synchronize`](crate::blocking::Bank::synchronize).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn synchronize(&mut self, credentials: &Credentials) -> Stepped<SyncSummary, Synchronize> {
        let result = self.drive(credentials, Ok(session::synchronize())).await;
        if let Err(error) = &result {
            if session::needs_parameters(self.access.state(), error) {
                // Best effort, as in the blocking twin.
                drop(self.access.fetch_bank_parameters().await);
            }
        }
        result
    }

    /// The async twin of [`blocking::Bank::tan_media`](crate::blocking::Bank::tan_media).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn tan_media(&mut self, credentials: &Credentials) -> Stepped<Vec<TanMedium>, TanMedia> {
        let start = session::tan_media(self.access.dialog_state());
        self.drive(credentials, Ok(start)).await
    }

    /// The async twin of [`blocking::Bank::login`](crate::blocking::Bank::login).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn login(&mut self, credentials: &Credentials) -> Stepped<(), Login> {
        self.drive(credentials, Ok(session::login())).await
    }

    /// The async twin of [`blocking::Bank::logout`](crate::blocking::Bank::logout).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn logout(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        self.facade.admit(self.access.dialog_state(), Need::Any)?;
        Ok(self.access.end(credentials).await?)
    }

    /// The async twin of [`blocking::Bank::change_pin`](crate::blocking::Bank::change_pin).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn change_pin(&mut self, credentials: &Credentials, new_pin: Pin) -> Stepped<Credentials, ChangePin> {
        let start = session::change_pin(self.access.dialog_state(), new_pin);
        self.drive(credentials, Ok(start)).await
    }

    /// The async twin of [`blocking::Bank::lock_pin`](crate::blocking::Bank::lock_pin).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn lock_pin(&mut self, credentials: &Credentials) -> Stepped<(), LockPin> {
        let start = session::lock_pin(self.access.dialog_state());
        self.drive(credentials, Ok(start)).await
    }

    /// The async twin of [`blocking::Bank::unlock_pin`](crate::blocking::Bank::unlock_pin).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn unlock_pin(&mut self, credentials: &Credentials) -> Stepped<(), UnlockPin> {
        self.drive(credentials, Ok(session::unlock_pin())).await
    }
}
