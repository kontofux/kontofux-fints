//! Reading: accounts, balances, transactions, electronic statements,
//! depots, and the instant payment status.

use kontofux_fints::blocking::{Store, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{
    Accounts, AcknowledgeStatements, Balance, Balances, DepotStatement, DepotTransactions, ElectronicStatements,
    InstantPaymentStatus, InstantStatus, SecuritiesOrderState, SecuritiesOrders, Statement, StatementOverview,
    StatementSummary,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::OrderId;

use super::{Bank, Stepped};
use crate::depot::{self as securities, DepotActivity, Holdings};
use crate::documents::{self, Documents};
use crate::error::Error;
use crate::period::Period;
use crate::plan;
use crate::transactions::Transactions;
use crate::{calls, collect};

impl<T: Transport, S: Store> Bank<T, S> {
    /// The user's SEPA accounts with IBAN and BIC (`HKSPA`), all pages.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], nothing sent;
    /// [`Error::Incomplete`] where the bank listed accounts the library
    /// cannot represent (the others are inside); the bank's refusals.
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
    /// if let Step::Done(reply) = bank.accounts(&credentials)? {
    ///     for account in reply.value() {
    ///         println!("{:?}", account.reference().iban());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn accounts(&mut self, credentials: &Credentials) -> Stepped<Vec<Account>, Accounts> {
        let start = calls::accounts(self.max_pages());
        self.drive(credentials, start)
    }

    /// The balances of `account`: booked, pending, credit line, available.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`],
    /// nothing sent; the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockBalance, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    /// # let mock = MockBank::new(Scenario::new().balance(balance));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.balance(&credentials, &account)? {
    ///     println!("{}", reply.value().booked().amount());
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn balance(&mut self, credentials: &Credentials, account: &Account) -> Stepped<Balances, Balance> {
        self.drive(credentials, calls::balance(account))
    }

    /// The transactions of `account` in `period`, read into typed entries
    /// ([`Transactions`]).
    ///
    /// The facade asks for the format the bank offers (camt where both
    /// are), keeps `period` within the bank's retention, follows the bank's
    /// touchdown points (a challenge can come on any page; [`Bank::resume`]
    /// goes on where it interrupted) and reads what the pages carry. The
    /// result is complete or an error: an entry that cannot be read makes
    /// it [`Error::Incomplete`], with what was read inside
    /// ([`Incomplete::into_partial`](crate::Incomplete::into_partial)).
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], nothing sent;
    /// [`Error::Incomplete`]; [`Error::Statement`] for a document that
    /// cannot be read at all; [`Error::Limit`] beyond the bounds of the
    /// access or of [`BankBuilder::document_limits`](super::BankBuilder::document_limits);
    /// the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Period, Step};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let since = fixtures::date(1, 1);
    /// if let Step::Done(reply) = bank.transactions(&credentials, &account, Period::since(since))? {
    ///     for transaction in reply.value().booked() {
    ///         println!("{:?}", transaction.amount());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn transactions(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        period: Period,
    ) -> Stepped<Transactions, Statement> {
        let bounds = (self.facade.today(), self.max_pages(), &self.facade.limits);
        let start = collect::transactions(self.access.state(), bounds, account, period);
        self.drive(credentials, start)
    }

    /// The overview of the electronic statements of `account` (`HKKAU`):
    /// number, year, whether fetched and acknowledged.
    ///
    /// # Errors
    ///
    /// As [`Bank::accounts`].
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
    /// # let account = bank.known_accounts()[0].clone();
    /// let overview = bank.statement_overview(&credentials, &account)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn statement_overview(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<StatementSummary>, StatementOverview> {
        let start = calls::statement_overview(account, self.max_pages());
        self.drive(credentials, start)
    }

    /// The new electronic statements of `account` as PDF documents.
    ///
    /// **Store them, then call [`Bank::acknowledge_documents`] as the very
    /// next call** where [`Documents::needs_acknowledgement`] says so: the
    /// bank regards them as delivered only then. Documents
    /// never acknowledged come again; nothing is lost. Where
    /// [`Documents::has_more`], call this again after the acknowledgement.
    ///
    /// # Errors
    ///
    /// As [`Bank::accounts`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockElectronicStatement, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let mock = MockBank::new(Scenario::new().electronic_statement(MockElectronicStatement::new(fixtures::iban(fixtures::IBAN), 1, fixtures::pdf_document(1))));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let save = |_: &[u8]| ();
    /// if let Step::Done(reply) = bank.statement_documents(&credentials, &account)? {
    ///     for statement in reply.value().statements() {
    ///         save(statement.document().bytes());
    ///     }
    ///     bank.acknowledge_documents(&credentials, reply.value())?;
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn statement_documents(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Documents, ElectronicStatements> {
        let start = documents::statement_documents(account, self.max_pages());
        self.drive(credentials, start)
    }

    /// Acknowledges fetched electronic statements (`HKQTG`, [Messages
    /// C.9.4]) once the application has stored them, but those it left at
    /// the bank ([`Documents::leave_at_bank`]). Nothing is sent where the
    /// bank wants no acknowledgement, or every statement is left there.
    ///
    /// # Errors
    ///
    /// [`Error::Stale`], nothing sent, when another call went to the bank
    /// since the documents arrived: fetch them again (the bank delivers
    /// them again). [`Error::NotOffered`] when the bank wants a TAN for the
    /// acknowledgement (the facade cancels that challenge).
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::Step;
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.statement_documents(&credentials, &account)? {
    ///     // ... the application stores `reply.value().statements()` first ...
    ///     bank.acknowledge_documents(&credentials, reply.value())?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn acknowledge_documents(
        &mut self,
        credentials: &Credentials,
        documents: &Documents,
    ) -> Result<Reply<()>, Error> {
        let start: Option<plan::Start<AcknowledgeStatements>> =
            documents::acknowledgement(documents, self.facade.exchanges())?;
        match start {
            Some(start) => plan::settled(self.drive(credentials, Ok(start))),
            None => Ok(Reply::new(())),
        }
    }

    /// What `depot` holds, as typed values [Messages C.4.3.1]: the MT 535
    /// fragments of all pages joined and read.
    ///
    /// # Errors
    ///
    /// As [`Bank::transactions`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockDepot, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new().depot(MockDepot::new(fixtures::iban("DE97000000009900000001"))));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// let depot = bank.depots()[0].clone();
    /// let holdings = bank.holdings(&credentials, &depot)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn holdings(&mut self, credentials: &Credentials, depot: &Account) -> Stepped<Holdings, DepotStatement> {
        let start = securities::holdings(depot, self.facade.limits.clone(), self.max_pages());
        self.drive(credentials, start)
    }

    /// What moved in `depot` in `period` [Messages C.4.3.2]: purchases,
    /// sales, transfers, corporate actions (MT 536).
    ///
    /// # Errors
    ///
    /// As [`Bank::transactions`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockDepot, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Period;
    /// # let mock = MockBank::new(Scenario::new().depot(MockDepot::new(fixtures::iban("DE97000000009900000001"))));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// let depot = bank.depots()[0].clone();
    /// let activity = bank.depot_transactions(&credentials, &depot, Period::all())?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn depot_transactions(
        &mut self,
        credentials: &Credentials,
        depot: &Account,
        period: Period,
    ) -> Stepped<DepotActivity, DepotTransactions> {
        let start = securities::depot_transactions(depot, period, self.facade.limits.clone(), self.max_pages());
        self.drive(credentials, start)
    }

    /// The states of the orders of `depot`, all pages [Messages C.4.2.2.3],
    /// with a copy of each order where the bank allows it.
    ///
    /// # Errors
    ///
    /// As [`Bank::accounts`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockDepot, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// # let mock = MockBank::new(Scenario::new().depot(MockDepot::new(fixtures::iban("DE97000000009900000001"))));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// let depot = bank.depots()[0].clone();
    /// let orders = bank.securities_orders(&credentials, &depot)?;
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn securities_orders(
        &mut self,
        credentials: &Credentials,
        depot: &Account,
    ) -> Stepped<Vec<SecuritiesOrderState>, SecuritiesOrders> {
        let start = securities::securities_orders(self.access.state(), depot, self.max_pages());
        self.drive(credentials, start)
    }

    /// The status of an instant payment (`HKIPS`, mandatory where instant
    /// payments are offered [Messages C.10.2.9.2]): ask while the receipt
    /// says it is not final ([`OrderReceipt::status`](crate::OrderReceipt::status)).
    ///
    /// # Errors
    ///
    /// As [`Bank::balance`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::OrderId;
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let order_id = OrderId::new("IPZ-1").expect("an id");
    /// // `order_id` from the receipt of the instant transfer
    /// let status = bank.instant_status(&credentials, &account, &order_id);
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn instant_status(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        order_id: &OrderId,
    ) -> Stepped<InstantPaymentStatus, InstantStatus> {
        self.drive(credentials, calls::instant_status(account, order_id))
    }
}
