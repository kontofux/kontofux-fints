//! Setup and the dialog: synchronisation, TAN media, login, logout, and the
//! PIN.

use kontofux_fints::blocking::{Store, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{ChangePin, LockPin, Login, SyncSummary, Synchronize, TanMedia, TanMedium, UnlockPin};
use kontofux_fints::sca::Credentials;
use kontofux_fints::types::Pin;

use super::{Bank, Stepped};
use crate::error::Error;
use crate::plan::Need;
use crate::session;

impl<T: Transport, S: Store> Bank<T, S> {
    /// Synchronises the access in a dialog of its own: obtains the system
    /// id, the bank and user parameter data and the TAN methods the bank
    /// allows the user. The first call of a first-time setup; afterwards
    /// choose a TAN method where [`Bank::tan_method_required`] says so.
    ///
    /// A bank that refuses the synchronisation without a TAN method (9075)
    /// and lists several methods fails it with
    /// [`Remedy::ChooseTanMethod`](kontofux_fints::error::Remedy::ChooseTanMethod),
    /// the methods learned: choose one, then synchronise again. A chosen
    /// method that needs a TAN medium fails with
    /// [`Error::Setup`]`(`[`SetupRequired::TanMedium`](kontofux_fints::error::SetupRequired::TanMedium)`)`
    /// before anything is sent (remedy `ChooseTanMethod` as well): list the
    /// media with [`Bank::tan_media`], choose one with
    /// [`Bank::select_tan_medium`], then synchronise again; synchronising
    /// again first only repeats the error. A
    /// synchronisation the bank refused without sending its parameter data
    /// is followed by an anonymous dialog that fetches them (where the
    /// bank's rules allow one), so that [`Bank::tan_methods`] lists the
    /// methods to choose from; the call's error stays the synchronisation's,
    /// whatever the anonymous dialog gives.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while a dialog is open (log out first); the bank's
    /// refusals ([`Error::WrongPin`], [`Error::AccessLocked`], …).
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
    /// if let Step::Done(_) = bank.synchronize(&credentials)? {
    ///     if bank.tan_method_required() {
    ///         let method = bank.tan_methods()[0].id(); // the user's choice
    ///         bank.select_tan_method(method)?;
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn synchronize(&mut self, credentials: &Credentials) -> Stepped<SyncSummary, Synchronize> {
        let result = self.drive(credentials, Ok(session::synchronize()));
        if let Err(error) = &result {
            if session::needs_parameters(self.access.state(), error) {
                // Best effort: many banks refuse anonymous dialogs, and the
                // synchronisation's error is what the call reports.
                drop(self.access.fetch_bank_parameters());
            }
        }
        result
    }

    /// The user's TAN media (phones, TAN generators), to choose one where
    /// [`Bank::tan_medium_required`] says so. In the open dialog, or in a
    /// dialog of its own when logged out.
    ///
    /// # Errors
    ///
    /// [`Error::Setup`] without a synchronised access and a TAN method;
    /// [`Error::Busy`] while a challenge waits.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let media = bank.tan_media(&credentials)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn tan_media(&mut self, credentials: &Credentials) -> Stepped<Vec<TanMedium>, TanMedia> {
        let start = session::tan_media(self.access.dialog_state());
        self.drive(credentials, Ok(start))
    }

    /// Opens the dialog the following calls run in. The result is what the
    /// bank said, with its messages to the user
    /// ([`Reply::bank_messages`]: show them), or a challenge where the bank
    /// wants strong customer authentication for the login itself: answer
    /// it with [`Bank::resume`].
    ///
    /// Where the bank refuses the system id (9391), the facade synchronises
    /// once and logs in again; where that synchronisation needs the user,
    /// the refusal is returned ([`Error::remedy`] says `Resynchronize`).
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while a dialog is open; [`Error::Setup`] before
    /// synchronisation or the choice of a TAN method; the bank's refusals
    /// ([`Error::WrongPin`], [`Error::AccessLocked`],
    /// [`Error::NewLoginData`]).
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
    /// if let Step::Done(reply) = bank.login(&credentials)? {
    ///     for message in reply.bank_messages() {
    ///         println!("{}: {}", message.subject(), message.text());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn login(&mut self, credentials: &Credentials) -> Stepped<(), Login> {
        self.drive(credentials, Ok(session::login()))
    }

    /// Ends the dialog and returns what the bank said. Without a dialog
    /// nothing is sent and the reply is empty; the dialog is gone in every
    /// case, also when the end could not be sent.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while a challenge waits (answer or drop it first);
    /// the errors of the exchange.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// bank.logout(&credentials)?;
    /// assert!(!bank.is_logged_in());
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn logout(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        self.facade.admit(self.access.dialog_state(), Need::Any)?;
        Ok(self.access.end(credentials)?)
    }

    /// Changes the user's PIN to `new_pin` [PINTAN C.1.1]: in the open
    /// dialog, which the facade then ends with the new PIN; or, logged out,
    /// in a dialog of its own (a PIN the bank wants changed before any
    /// login). The result is the credentials to use from then on.
    ///
    /// The usual result is a TAN challenge; answer it with
    /// [`Bank::resume`]. **Keep a copy of `new_pin` until the change is
    /// settled**: after an [`Error::InDoubt`] the bank may or may not have
    /// it, and nothing more is sent with the old one (let the next login
    /// tell: the new PIN first, once, because each refused attempt counts
    /// towards the lock); an [`Error::PinChanged`] means it does. If the
    /// facade [is logged in](Self::is_logged_in) after that, the dialog is
    /// yours to end: [`Self::logout`] with the new credentials.
    ///
    /// # Errors
    ///
    /// [`Error::Other`] for a PIN outside the bank's rules (its length,
    /// [`Capabilities::pin_length`](crate::Capabilities::pin_length), or a
    /// character FinTS cannot send), nothing sent: its
    /// [`source`](std::error::Error::source) is the protocol library's
    /// [`Error::Invalid`](kontofux_fints::Error::Invalid) about the field
    /// `pin`. [`Error::NotOffered`] if the bank offers no PIN change;
    /// [`Error::Busy`] while a challenge waits; the bank's refusals.
    /// [`Error::InDoubt`] also where the bank says nothing but that it ended
    /// the dialog (9800): it may have changed the PIN before.
    ///
    /// Logged out, a bank that wants strong customer authentication for the
    /// dialog itself gives
    /// [`NotOffered::AuthenticationRequired`](crate::NotOffered::AuthenticationRequired).
    /// Then the change was not sent, [`Error::order_fate`] is
    /// [`OrderFate::NotExecuted`](crate::OrderFate::NotExecuted), the record
    /// of orders holds nothing of it, and the same call may be made again
    /// after [`Self::login`], whose challenge the user answers.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Challenge, Step};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// let mut step = bank.change_pin(&credentials, fixtures::new_pin())?;
    /// while let Step::Challenge(Challenge::Tan(challenge)) = step {
    ///     step = bank.resume(&credentials, challenge.answer(fixtures::tan()))?;
    /// }
    /// if let Step::Done(reply) = step {
    ///     let new_credentials = reply.into_value(); // the dialog has ended
    ///     bank.login(&new_credentials)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn change_pin(&mut self, credentials: &Credentials, new_pin: Pin) -> Stepped<Credentials, ChangePin> {
        let start = session::change_pin(self.access.dialog_state(), new_pin);
        self.drive(credentials, Ok(start))
    }

    /// Locks the PIN/TAN access at the bank [PINTAN C.1.2], for example
    /// after the PIN became known to someone else. Logged out, in a dialog
    /// of its own; logged in, in the open dialog, which is closed then.
    /// Nothing is sent after a confirmed lock or one in doubt: the bank
    /// times the dialog out. Where the bank offers it, [`Self::unlock_pin`]
    /// lifts the lock; otherwise only the bank can.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] while a challenge waits; the bank's refusals.
    /// [`Error::InDoubt`] also where the bank says nothing but that it ended
    /// the dialog (9800): the access may be locked. Logged out,
    /// [`NotOffered::AuthenticationRequired`](crate::NotOffered::AuthenticationRequired)
    /// as for [`Self::change_pin`]: nothing was locked and nothing is left in
    /// the record; the same call may be made again after [`Self::login`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// let locked = bank.lock_pin(&credentials)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn lock_pin(&mut self, credentials: &Credentials) -> Stepped<(), LockPin> {
        let start = session::lock_pin(self.access.dialog_state());
        self.drive(credentials, Ok(start))
    }

    /// Lifts a lock of the PIN [PINTAN C.2.3] that a bank reports with 3931
    /// "PIN gesperrt, Entsperren … möglich" or 9930, with the right PIN and
    /// usually a TAN. Only logged out, in a dialog of its own, where the
    /// bank offers it
    /// ([`Service::PinUnlock`](crate::Service::PinUnlock)).
    ///
    /// **Banks usually allow a single attempt**: let the user check the PIN
    /// before the call, and never repeat it on your own.
    ///
    /// # Errors
    ///
    /// [`Error::NotOffered`] if the bank does not offer it, or lets the
    /// user only in with strong customer authentication for the dialog
    /// itself; [`Error::Busy`] while logged in or while a challenge waits;
    /// the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Challenge, Step};
    /// # let mock = MockBank::new(Scenario::new().pin_locked());
    /// # let prepared = MockBank::new(Scenario::new());
    /// # let credentials = fixtures::credentials();
    /// # let mut first = Bank::builder(prepared.setup(), prepared.clone()).clock(FixedClock::default()).build();
    /// # first.synchronize(&credentials)?;
    /// # first.select_tan_method(fixtures::tan_method())?;
    /// # let state = first.state_bytes();
    /// # let mut bank =
    /// #     Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).state(&state)?.build();
    /// let mut step = bank.unlock_pin(&credentials)?;
    /// while let Step::Challenge(Challenge::Tan(challenge)) = step {
    ///     step = bank.resume(&credentials, challenge.answer(fixtures::tan()))?;
    /// }
    /// bank.login(&credentials)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn unlock_pin(&mut self, credentials: &Credentials) -> Stepped<(), UnlockPin> {
        self.drive(credentials, Ok(session::unlock_pin()))
    }
}
