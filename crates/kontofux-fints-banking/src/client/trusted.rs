//! The async twin of [`crate::blocking`]'s trusted payees.

use kontofux_fints::client::{Store, Transport};
use kontofux_fints::op::{
    AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee, TrustedPayee, TrustedPayeeDetails, TrustedPayees,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::OrderRef;

use super::{Bank, Stepped};
use crate::calls;
use crate::error::Error;
use crate::orders::{self, PreparedOrder};

impl<T: Transport, S: Store> Bank<T, S> {
    /// The async twin of [`blocking::Bank::trusted_payees`](crate::blocking::Bank::trusted_payees).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn trusted_payees(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<TrustedPayee>, TrustedPayees> {
        let start = calls::trusted_payees(account, self.max_pages());
        self.drive(credentials, start).await
    }
}

impl<T, S> Bank<T, S> {
    /// The async twin of [`blocking::Bank::prepare_add_trusted_payee`](crate::blocking::Bank::prepare_add_trusted_payee).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_add_trusted_payee(
        &mut self,
        account: &Account,
        details: &TrustedPayeeDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<AddTrustedPayee>, Error> {
        orders::add_trusted_payee(&self.ready()?, account, details, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_change_trusted_payee`](crate::blocking::Bank::prepare_change_trusted_payee).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_change_trusted_payee(
        &mut self,
        account: &Account,
        entry: &TrustedPayee,
        details: &TrustedPayeeDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<ChangeTrustedPayee>, Error> {
        orders::change_trusted_payee(&self.ready()?, account, entry, details, reference)
    }

    /// The async twin of [`blocking::Bank::prepare_remove_trusted_payee`](crate::blocking::Bank::prepare_remove_trusted_payee).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn prepare_remove_trusted_payee(
        &mut self,
        account: &Account,
        entry: &TrustedPayee,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<RemoveTrustedPayee>, Error> {
        orders::remove_trusted_payee(&self.ready()?, account, entry, reference)
    }
}
