//! The user's exemption orders ("Freistellungsaufträge" [Messages C.9.1]):
//! the list, and the orders that change it.

use kontofux_fints::blocking::{Store, Transport};
use kontofux_fints::op::{
    ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder, ExemptionOrder, ExemptionOrderDetails,
    ExemptionOrders,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::OrderRef;

use super::{Bank, Stepped};
use crate::calls;
use crate::error::Error;
use crate::orders::{self, PreparedOrder};

impl<T: Transport, S: Store> Bank<T, S> {
    /// The user's exemption orders at the bank (`HKFRD`), all pages: up to
    /// their amount the bank pays investment income without withholding tax.
    /// Those valid in `years` (at most 9), or every one the bank keeps where
    /// it is empty.
    ///
    /// They hold for all accounts of the user at the bank. One that holds
    /// for several years is listed once for each, one that changed within a
    /// year several times; a certificate of the tax office
    /// ([`ExemptionKind::Certificate`](crate::ExemptionKind::Certificate))
    /// is in the list, too.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`],
    /// nothing sent; the bank's refusals; [`Error::Incomplete`] with the
    /// orders that were read where the bank cut the list and its version of
    /// the request cannot continue it
    /// ([`Gap::CutWithoutContinuation`](crate::Gap::CutWithoutContinuation)):
    /// asking for fewer years may help.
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
    /// if let Step::Done(reply) = bank.exemption_orders(&credentials, &[2026])? {
    ///     for order in reply.value() {
    ///         println!("{} to {:?}: {:?}, used {:?}", order.valid_from(), order.valid_to(), order.amount(), order.used());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn exemption_orders(
        &mut self,
        credentials: &Credentials,
        years: &[u16],
    ) -> Stepped<Vec<ExemptionOrder>, ExemptionOrders> {
        let start = calls::exemption_orders(years, self.max_pages());
        self.drive(credentials, start)
    }
}

impl<T, S> Bank<T, S> {
    /// Prepares a new exemption order (`HKFRA`) for all accounts of the user
    /// at the bank of `account`, one of the user's own.
    ///
    /// The user declares this to the tax office through the bank: show the
    /// amount, the period, the marital status and, for a joint order, that
    /// the user acts with the partner's agreement
    /// ([`OrderSummary::exemption_order`](crate::OrderSummary::exemption_order)).
    /// The library checks no legal limit, neither the saver's allowance nor
    /// that the amounts at all banks together keep to it: tell the user.
    ///
    /// Submitted like every order ([`Bank::submit`]); the receipt names the
    /// bank's id, if the bank returns one. After an unclear answer
    /// ([`Error::InDoubt`]) a list that has the order settles the doubt; one
    /// without it does not, because the bank may carry the order out later.
    ///
    /// # Errors
    ///
    /// Nothing is sent: [`Error::Setup`], [`Error::OrdersUnsettled`];
    /// [`Error::NotOffered`]; [`Error::Field`] for an amount that is not in
    /// euro, negative or has a fraction of a cent
    /// ([`Field::Amount`](crate::Field::Amount)), an end before the
    /// beginning ([`Field::ValidTo`](crate::Field::ValidTo)), or a joint
    /// order without the partner's agreement
    /// ([`Field::PartnerConsent`](crate::Field::PartnerConsent)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Date, ExemptionOrderDetails, MaritalStatus};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let from = Date::new(2027, 1, 1).expect("a date");
    /// let amount = Amount::eur("800").expect("an amount");
    /// let details = ExemptionOrderDetails::new(amount, from, MaritalStatus::Single);
    /// let order = bank.prepare_exemption_order(&account, &details, None)?;
    /// let step = bank.submit(&credentials, order)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_exemption_order(
        &mut self,
        account: &Account,
        details: &ExemptionOrderDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<CreateExemptionOrder>, Error> {
        orders::create_exemption_order(&self.ready()?, account, details, reference)
    }

    /// Prepares a change of an exemption order (`HKFRN`), one the bank just
    /// listed. What was said for [`Bank::prepare_exemption_order`] holds here,
    /// too.
    ///
    /// `details` replace the amount, the period and the marital status, all
    /// three: carry over what stays, the last day
    /// ([`until`](ExemptionOrderDetails::until)) as well, or the order holds
    /// until it is revoked. An order valid for several years can be listed
    /// once for each; entries with the same id are one order, and changing
    /// or deleting one of them affects all of it.
    ///
    /// `order` counts only for the login that listed it
    /// ([`ExemptionOrder`]). Where the list was read in the open dialog,
    /// [`Bank::submit`] refuses an order the last one does not have
    /// unchanged ([`Field::ExemptionOrder`](crate::Field::ExemptionOrder)),
    /// so read the years it is valid in last; where none was read, nothing
    /// is compared. An order on an exemption order uses the entry up: before
    /// the next one, also after a refusal or a wrong TAN, read the list
    /// again.
    ///
    /// Compare the new amount with what was already used
    /// ([`ExemptionOrder::used`]): the bank refuses a lower one.
    ///
    /// # Errors
    ///
    /// As [`Bank::prepare_exemption_order`]; [`Error::NotOffered`] also for
    /// a certificate, and for an order the bank listed without its id or
    /// amount, or whose bank is unclear
    /// ([`ExemptionOrder::bank_is_unclear`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockExemptionOrder, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, ExemptionOrderDetails, Step};
    /// # let listed = MockExemptionOrder::new("F-1", fixtures::euros(80_000), fixtures::date(1, 1));
    /// # let mock = MockBank::new(Scenario::new().exemption_order(listed));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.exemption_orders(&credentials, &[])? {
    ///     let order = &reply.value()[0];
    ///     let amount = Amount::eur("500").expect("an amount");
    ///     let status = order.marital_status().expect("listed; ask the user otherwise");
    ///     let mut details = ExemptionOrderDetails::new(amount, order.valid_from(), status);
    ///     if let Some(end) = order.valid_to() {
    ///         details = details.until(end);
    ///     }
    ///     let change = bank.prepare_change_exemption_order(&account, order, &details, None)?;
    ///     let step = bank.submit(&credentials, change)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_change_exemption_order(
        &mut self,
        account: &Account,
        order: &ExemptionOrder,
        details: &ExemptionOrderDetails,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<ChangeExemptionOrder>, Error> {
        orders::change_exemption_order(&self.ready()?, account, order, details, reference)
    }

    /// Prepares the deletion of an exemption order (`HKFRL`): the bank
    /// withholds tax on investment income from then on. `order` as for
    /// [`Bank::prepare_change_exemption_order`]: entries of several years
    /// with one id are deleted together. `partner_consent` says that the user
    /// acts with the partner's agreement, which a joint order needs and only
    /// an explicit act of the user may state. For another order it is not
    /// sent.
    ///
    /// # Errors
    ///
    /// Nothing is sent: [`Error::Setup`], [`Error::OrdersUnsettled`];
    /// [`Error::NotOffered`] as for a change; [`Error::Field`] for a joint
    /// order without the partner's agreement
    /// ([`Field::PartnerConsent`](crate::Field::PartnerConsent)) and for one
    /// whose marital status the bank did not list
    /// ([`Field::MaritalStatus`](crate::Field::MaritalStatus)): ask the user
    /// and add it with [`ExemptionOrder::with_marital_status`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockExemptionOrder, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let listed = MockExemptionOrder::new("F-1", fixtures::euros(80_000), fixtures::date(1, 1));
    /// # let mock = MockBank::new(Scenario::new().exemption_order(listed));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.exemption_orders(&credentials, &[])? {
    ///     let deletion = bank.prepare_delete_exemption_order(&account, &reply.value()[0], false, None)?;
    ///     let step = bank.submit(&credentials, deletion)?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn prepare_delete_exemption_order(
        &mut self,
        account: &Account,
        order: &ExemptionOrder,
        partner_consent: bool,
        reference: Option<OrderRef>,
    ) -> Result<PreparedOrder<DeleteExemptionOrder>, Error> {
        orders::delete_exemption_order(&self.ready()?, account, order, partner_consent, reference)
    }
}
