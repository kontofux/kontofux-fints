//! The user's trusted payees ("PSD2 Whitelist" [Messages C.11.4]): the
//! list, and the orders that change it.

use kontofux_fints::blocking::{Store, Transport};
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
    /// The payees the user trusts (`HKPWB`), all pages: the bank may execute
    /// payments to them without asking for a TAN.
    ///
    /// The list belongs to the user, not to an account; `account` is any of
    /// the user's own and named only to a bank that asks for one. The bank
    /// may change the list on other ways: read it anew before changing it.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`],
    /// nothing sent; the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.trusted_payees(&credentials, &account)? {
    ///     for entry in reply.value() {
    ///         println!("{:?}: {:?} {:?}", entry.entry_name(), entry.name(), entry.account());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn trusted_payees(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<TrustedPayee>, TrustedPayees> {
        let start = calls::trusted_payees(account, self.max_pages());
        self.drive(credentials, start)
    }
}

impl<T, S> Bank<T, S> {
    /// Prepares a new entry of the user's trusted payees (`HKPWE`).
    ///
    /// **From then on the bank may execute payments to this account without
    /// asking for a TAN.** Show the user the payee, the account and this
    /// consequence, and prepare it only on the user's explicit wish, never
    /// as a side effect of a transfer. The summary
    /// ([`OrderSummary::trusted_payee`](crate::OrderSummary::trusted_payee))
    /// shows what is sent. `account` as for [`Bank::trusted_payees`].
    ///
    /// Submitted like every order ([`Bank::submit`]); the receipt names the
    /// bank's id of the entry, if the bank returns one. After an unclear
    /// answer ([`Error::InDoubt`]) a list that has the entry settles the
    /// doubt; one without it does not, because the bank may carry the order
    /// out later.
    ///
    /// # Errors
    ///
    /// Nothing is sent: [`Error::Setup`], [`Error::OrdersUnsettled`];
    /// [`Error::NotOffered`]; [`Error::Field`] for a name that is empty,
    /// longer than 70 characters or holds a character that cannot be sent
    /// ([`Field::PayeeName`](crate::Field::PayeeName),
    /// [`Field::EntryName`](crate::Field::EntryName)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::TrustedPayeeDetails;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let iban = fixtures::iban(fixtures::PAYEE_IBAN);
    /// let landlord = TrustedPayeeDetails::new("Max Vermieter", iban).called("Miete");
    /// let order = bank.prepare_add_trusted_payee(&account, &landlord, None)?;
    /// let step = bank.submit(&credentials, order)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_add_trusted_payee(
        &mut self,
        account: &Account,
        details: &TrustedPayeeDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<AddTrustedPayee>, Error> {
        orders::add_trusted_payee(&self.ready()?, account, details, reference)
    }

    /// Prepares a change of an entry of the trusted payees (`HKPWA`), one
    /// the bank just listed, to `details`. What was said for
    /// [`Bank::prepare_add_trusted_payee`] holds for the new account, too.
    ///
    /// `entry` counts only for the login that listed it ([`TrustedPayee`]).
    /// Where the list was read in the open dialog, [`Bank::submit`] refuses
    /// an entry the last one does not have unchanged
    /// ([`Field::TrustedPayee`](crate::Field::TrustedPayee)); where none
    /// was, nothing is compared, so read it first. An order on an entry uses
    /// it up: before the next one, also after a refusal or a wrong TAN, read
    /// the list again.
    ///
    /// `details` are the whole new entry: without
    /// [`called`](TrustedPayeeDetails::called) it gets the payee's name, so
    /// carry the entry's own name over to keep it.
    ///
    /// Few banks offer it, and one may let only a part be changed
    /// ([`Capabilities::trusted_payee_changes`](crate::Capabilities::trusted_payee_changes));
    /// removing the entry and adding it anew does the same.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_add_trusted_payee`]; [`Error::NotOffered`] also
    /// for a change of something the bank does not let be changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockTrustedPayee, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Step, TrustedPayeeDetails};
    /// # let listed = MockTrustedPayee::new("T-1", "Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN));
    /// # let mock = MockBank::new(Scenario::new().trusted_payee(listed));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let new_iban = fixtures::iban(fixtures::SECOND_IBAN);
    /// if let Step::Done(reply) = bank.trusted_payees(&credentials, &account)? {
    ///     let entry = &reply.value()[0];
    ///     let mut moved = TrustedPayeeDetails::new("Max Vermieter", new_iban);
    ///     if let Some(entry_name) = entry.entry_name() {
    ///         moved = moved.called(entry_name);
    ///     }
    ///     let order = bank.prepare_change_trusted_payee(&account, entry, &moved, None)?;
    ///     let step = bank.submit(&credentials, order)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_change_trusted_payee(
        &mut self,
        account: &Account,
        entry: &TrustedPayee,
        details: &TrustedPayeeDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<ChangeTrustedPayee>, Error> {
        orders::change_trusted_payee(&self.ready()?, account, entry, details, reference)
    }

    /// Prepares the removal of an entry of the trusted payees (`HKPWL`):
    /// payments to it need a TAN again like any other. `entry` as for
    /// [`Bank::prepare_change_trusted_payee`]: of this login, and as the last
    /// list of the dialog has it.
    ///
    /// # Errors
    ///
    /// Nothing is sent: [`Error::Setup`], [`Error::OrdersUnsettled`],
    /// [`Error::NotOffered`]; [`Error::Other`] for an entry known only by
    /// its id ([`TrustedPayee::from_id`]) where the bank wants to be told
    /// what it says: pass one the bank listed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockTrustedPayee, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let listed = MockTrustedPayee::new("T-1", "Max Vermieter", fixtures::iban(fixtures::PAYEE_IBAN));
    /// # let mock = MockBank::new(Scenario::new().trusted_payee(listed));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.trusted_payees(&credentials, &account)? {
    ///     let order = bank.prepare_remove_trusted_payee(&account, &reply.value()[0], None)?;
    ///     let step = bank.submit(&credentials, order)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_remove_trusted_payee(
        &mut self,
        account: &Account,
        entry: &TrustedPayee,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<RemoveTrustedPayee>, Error> {
        orders::remove_trusted_payee(&self.ready()?, account, entry, reference)
    }
}
