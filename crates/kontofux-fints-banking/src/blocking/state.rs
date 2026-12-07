//! What the bank access knows without asking the bank: configuration,
//! dialog, state, TAN methods, accounts, capabilities. No I/O.

use kontofux_fints::blocking::DialogState;
use kontofux_fints::cancel::CancelToken;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::{Account, Capabilities, TanMethod};
use kontofux_fints::types::{TanMediumName, TanMethodId};
use kontofux_fints_formats::Limits;

use super::Bank;
use crate::error::Error;

impl<T, S> Bank<T, S> {
    /// The configuration: bank, user, product, limits.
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
    /// assert_eq!(bank.setup().bank(), &fixtures::bank_code());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn setup(&self) -> &Setup {
        self.access.setup()
    }

    /// The bounds of the documents the facade reads.
    pub fn document_limits(&self) -> &Limits {
        &self.facade.limits
    }

    /// The token that cancels the calls of the bank
    /// ([`BankBuilder::cancel_token`](super::BankBuilder::cancel_token)).
    pub fn cancel_token(&self) -> &CancelToken {
        self.access.cancel_token()
    }

    /// Replaces the token that cancels the calls of the bank: a token stays
    /// cancelled, so a bank whose call was cancelled needs a new one before
    /// it sends anything again, [`Bank::logout`] included.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::CancelToken;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// let cancel = CancelToken::new();
    /// bank.set_cancel_token(cancel.clone());
    /// cancel.cancel();
    /// assert!(bank.synchronize(&credentials).is_err(), "nothing is sent");
    /// bank.set_cancel_token(CancelToken::new());
    /// bank.synchronize(&credentials)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_cancel_token(&mut self, token: CancelToken) {
        self.access.set_cancel_token(token);
    }

    /// Whether the dialog of [`Bank::login`] is open.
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
    /// # let _ = bank.login(&credentials)?;
    /// assert!(bank.is_logged_in());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn is_logged_in(&self) -> bool {
        self.access.dialog_state() == DialogState::Open
    }

    /// The state of the dialog: none, open, or waiting inside a challenge
    /// the application holds.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::DialogState;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// assert_eq!(bank.dialog_state(), DialogState::Open);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn dialog_state(&self) -> DialogState {
        self.access.dialog_state()
    }

    /// The state to save when the application keeps it itself (without a
    /// store), for [`BankBuilder::state`](super::BankBuilder::state). Taking it marks it as saved
    /// ([`Bank::state_changed`]).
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
    /// if bank.state_changed() {
    ///     let saved: Vec<u8> = bank.state_bytes(); // keep it with the user's data
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn state_bytes(&mut self) -> Vec<u8> {
        self.facade.saved(self.access.state());
        self.access.state().to_bytes()
    }

    /// Whether the state changed since it was last taken with
    /// [`Bank::state_bytes`]: then save it again.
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
    /// let _ = bank.state_bytes();
    /// assert!(!bank.state_changed());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn state_changed(&self) -> bool {
        self.facade.changed(self.access.state())
    }

    /// The TAN methods the bank allows the user, after
    /// [`Bank::synchronize`].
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
    /// for method in bank.tan_methods() {
    ///     println!("{}: {}", method.id(), method.name());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn tan_methods(&self) -> &[TanMethod] {
        self.access.state().tan_methods()
    }

    /// The chosen TAN method.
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
    /// assert_eq!(bank.selected_tan_method().map(|method| method.id()), Some(fixtures::tan_method()));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn selected_tan_method(&self) -> Option<&TanMethod> {
        self.access.state().selected_tan_method()
    }

    /// Whether the user must choose a TAN method before [`Bank::login`]:
    /// not for a bank whose dialogs run in the one-step procedure (no
    /// strong customer authentication over FinTS, as ING in 2025).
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
    /// assert!(!bank.tan_method_required(), "chosen already");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn tan_method_required(&self) -> bool {
        let state = self.access.state();
        !state.uses_one_step() && state.selected_tan_method().is_none()
    }

    /// Chooses the TAN method for future dialogs. No I/O; saved with the
    /// next call that writes, or [`Bank::save`].
    ///
    /// # Errors
    ///
    /// [`Error::Choice`] for a method the bank does not allow the user.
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
    /// let method = bank.tan_methods()[0].id(); // the user's choice
    /// bank.select_tan_method(method)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), Error> {
        self.access.select_tan_method(id).map_err(Error::Choice)
    }

    /// Whether the chosen TAN method needs a TAN medium chosen
    /// ([`Bank::tan_media`], [`Bank::select_tan_medium`]).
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
    /// if bank.tan_medium_required() {
    ///     let _media = bank.tan_media(&credentials)?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn tan_medium_required(&self) -> bool {
        self.access.state().tan_medium_required()
    }

    /// Chooses the TAN medium (a phone, a TAN generator) for future
    /// dialogs. No I/O.
    ///
    /// # Errors
    ///
    /// [`Error::Choice`] where the chosen method takes no medium.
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
    /// // The name the user picked from `tan_media`.
    /// bank.select_tan_medium(fixtures::tan_medium())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), Error> {
        self.access.select_tan_medium(name).map_err(Error::Choice)
    }

    /// The user's accounts as the user parameter data list them, without
    /// I/O. Where the bank does not allow national account numbers in
    /// orders ("Nationale Kontoverbindung erlaubt" of `HISPAS`), take the
    /// accounts from [`Bank::accounts`] instead: they carry IBAN and BIC.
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
    /// for account in bank.known_accounts() {
    ///     println!("{}", account.holder());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn known_accounts(&self) -> &[Account] {
        self.access.state().user().map(|user| user.accounts()).unwrap_or_default()
    }

    /// The user's depots: the accounts of the user parameter data that
    /// permit the depot statement. A depot is no SEPA account and not among
    /// [`Bank::accounts`]. No I/O.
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
    /// assert!(bank.depots().is_empty(), "this user has no depot");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn depots(&self) -> Vec<Account> {
        crate::depot::depots(self.access.state())
    }

    /// What the bank offers the user, from the parameter data: per service,
    /// and per account ([`Capabilities::service`]); statement formats and
    /// retention, lead days, batch maxima. No I/O.
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Availability, Service};
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let account = bank.known_accounts()[0].clone();
    /// let instant = bank.capabilities().service(Service::InstantTransfer, Some(&account));
    /// let offered = !matches!(instant, Availability::NotOffered);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn capabilities(&self) -> Capabilities<'_> {
        self.access.state().capabilities()
    }

    /// Asks for fresh bank and user parameter data with the next dialog.
    /// No I/O.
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
    /// bank.refresh_parameters(); // with the next login
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn refresh_parameters(&mut self) {
        self.access.refresh_parameters();
    }
}
