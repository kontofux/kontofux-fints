//! Reading: accounts, balances, transactions, electronic statements,
//! depots, and the instant payment status.

use kontofux_fints::blocking::{Store, Transport};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{
    Accounts, AcknowledgeStatements, Balance, Balances, DepotStatement, DepotTransactions, ElectronicStatements,
    InstantPaymentStatus, InstantStatus, PendingTransactions, RecipientAccount, RecipientAccounts,
    SecuritiesOrderState, SecuritiesOrders, Statement, StatementOverview, StatementSummary,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::Account;
use kontofux_fints::types::{OrderId, SegmentId};

use super::{Bank, Stepped};
use crate::depot::{self as securities, DepotActivity, Holdings};
use crate::documents::{self, Documents};
use crate::error::Error;
use crate::period::Period;
use crate::plan;
use crate::transactions::Transactions;
use crate::{calls, collect, internal, pending};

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

    /// The accounts the bank accepts as recipients of a transfer from
    /// `account` within the bank ("SEPA-Übertrag", `HKCUB`), usually the
    /// user's own there, all pages; an empty list where it keeps none. For
    /// [`Bank::prepare_internal_transfer`].
    ///
    /// The list can change on other ways (on paper, at a terminal): read it
    /// anew before a transfer rather than keeping it. [`Bank::submit`] sends
    /// a transfer only to an account of the list read in the same dialog.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`],
    /// nothing sent; [`Error::Incomplete`] where the bank listed accounts
    /// that cannot be read (the others are inside); the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockRecipientAccount, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::Step;
    /// # let (own, savings) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::SECOND_IBAN));
    /// # let recipient = MockRecipientAccount::new(own, savings, fixtures::HOLDER);
    /// # let mock = MockBank::new(Scenario::new().recipient_account(recipient));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// if let Step::Done(reply) = bank.recipient_accounts(&credentials, &account)? {
    ///     for recipient in reply.value() {
    ///         println!("{:?} {:?}", recipient.name(), recipient.account().iban());
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn recipient_accounts(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<RecipientAccount>, RecipientAccounts> {
        let start = internal::recipient_accounts(account, self.max_pages());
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
    /// Some banks name the transactions not booked yet only in a list of
    /// their own: [`Bank::transactions_with_pending`] asks for it too.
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

    /// As [`Bank::transactions`], and where the answer names no pending
    /// transactions, the bank's own list of them (`HKVMK`), if it offers one
    /// for the account.
    ///
    /// [`Transactions::pending_list`] says where the pending transactions
    /// come from, [`Transactions::pending_is_complete`] whether they are all;
    /// [`Transactions::pending`] has them, whichever way they came:
    ///
    /// - **Never twice.** Pending transactions in the answer with the booked
    ///   ones win: the list is not asked for then
    ///   ([`PendingList::InStatement`]), nor where that part of the answer
    ///   has gaps. A pending document without any does not keep it from being
    ///   asked for; its "none" stands where the bank does not give the list
    ///   (see [`PendingList::InStatement`]).
    /// - **Never at the cost of the transactions.** Once those are read,
    ///   nothing about the list is an error of this call: a refusal, a lost
    ///   connection, an answer that cannot be read is
    ///   [`PendingList::Failed`], and the reply is the one
    ///   [`Bank::transactions`] would give. The failure can have ended the
    ///   dialog: check [`Bank::is_logged_in`] after each account, and ask for
    ///   no list any more in this session where it did
    ///   ([`PendingFailure::dialog`]).
    /// - **Never a TAN for the list.** Where the bank may ask for one, the
    ///   list is left out ([`PendingList::TanRequired`], or
    ///   [`PendingList::InStatement`] where the statement said "none");
    ///   [`Bank::pending_transactions`] asks for it when the application
    ///   wants to. A challenge of this call is always the statement's, as
    ///   with [`Bank::transactions`].
    ///
    /// The list knows no period: it holds what is pending now, also where
    /// `period` lies in the past. It is asked for after the statement and
    /// not compared with it: a transaction the bank booked in between is in
    /// neither until the next call, and one a bank still lists although it
    /// booked it is in both [`Transactions::booked`] and
    /// [`Transactions::pending`], as with a pending document of the
    /// statement.
    ///
    /// # Errors
    ///
    /// As [`Bank::transactions`], for the statement only.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockPendingItems, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{PendingList, Period, Step};
    /// # let items = MockPendingItems::new(fixtures::iban(fixtures::IBAN), vec![fixtures::pending_items_document()]);
    /// # let mock = MockBank::new(Scenario::new().pending_items(items));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let (mut store_pending, mut offer_to_ask) = (|_| (), || ());
    /// if let Step::Done(reply) = bank.transactions_with_pending(&credentials, &account, Period::all())? {
    ///     let transactions = reply.value();
    ///     match transactions.pending_list() {
    ///         // All there are, also none: they replace what was stored.
    ///         _ if transactions.pending_is_complete() => store_pending(transactions.pending().count()),
    ///         PendingList::TanRequired => offer_to_ask(),
    ///         // Not all: keep what was stored before.
    ///         other => println!("pending transactions unknown: {other:?}"),
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    ///
    /// [`PendingList::InStatement`]: crate::PendingList::InStatement
    /// [`PendingList::Failed`]: crate::PendingList::Failed
    /// [`PendingList::TanRequired`]: crate::PendingList::TanRequired
    /// [`PendingFailure::dialog`]: crate::PendingFailure::dialog
    pub fn transactions_with_pending(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        period: Period,
    ) -> Stepped<Transactions, Statement> {
        let bounds = (self.facade.today(), self.max_pages(), &self.facade.limits);
        let start = collect::transactions_with_pending(self.access.state(), bounds, account, period);
        self.drive(credentials, start)
    }

    /// The bank's own list of the transactions of `account` it has not
    /// booked yet (`HKVMK`), all pages: [`Transactions`] without booked ones.
    ///
    /// Unlike [`Bank::transactions_with_pending`] it asks also where the
    /// bank may want a TAN, and hands the challenge out: call it for a user
    /// who is there to answer. Whether the bank offers the list for the
    /// account and what it says about a TAN:
    /// [`Capabilities::service`](crate::Capabilities::service) with
    /// [`Service::PendingTransactions`](crate::Service::PendingTransactions).
    ///
    /// The list is an MT942, read like the one of a statement: the format has
    /// no status of its own, so that every entry is pending, whatever else
    /// the bank put into the document; an amount has the currency of its
    /// message, of which there can be several (after a change of the
    /// account's currency). An MT940 in its place is read too, its entries
    /// as pending.
    ///
    /// Do not add its transactions to those of a statement with
    /// [`PendingList::InStatement`](crate::PendingList::InStatement): they
    /// can be the same ones.
    ///
    /// # Errors
    ///
    /// [`Error::NotLoggedIn`], [`Error::Busy`], [`Error::NotOffered`],
    /// nothing sent; [`Error::Incomplete`], [`Error::Statement`] and
    /// [`Error::Limit`] as [`Bank::transactions`]; the bank's refusals.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, MockPendingItems, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Availability, Service, Step};
    /// # let items = MockPendingItems::new(fixtures::iban(fixtures::IBAN), vec![fixtures::pending_items_document()]);
    /// # let mock = MockBank::new(Scenario::new().pending_items(items));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let offered = bank.capabilities().service(Service::PendingTransactions, Some(&account));
    /// if offered != Availability::NotOffered {
    ///     if let Step::Done(reply) = bank.pending_transactions(&credentials, &account)? {
    ///         for transaction in reply.value().pending() {
    ///             println!("{:?}", transaction.amount());
    ///         }
    ///     }
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn pending_transactions(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Transactions, PendingTransactions> {
        let start = pending::pending_transactions(account, &self.facade.limits, self.max_pages());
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
        self.drive(credentials, calls::instant_status(InstantStatus::of(account, order_id)))
    }

    /// [`Bank::instant_status`] for a query the user did not ask for, as
    /// with a synchronisation in the background: never a challenge, so that
    /// no message and no approval reaches the user's phone.
    ///
    /// Where the bank's `HIPINS` demands a TAN for the query nothing is
    /// sent, even if this bank would have waived it. A bank that demands one
    /// against its `HIPINS` (9075) is not asked again with one, and from
    /// then on not at all by this call. The status stays unknown then: ask
    /// with [`Bank::instant_status`] when the user is there.
    ///
    /// # Errors
    ///
    /// [`Error::NotOffered`] with
    /// [`NotOffered::AuthenticationRequired`](crate::NotOffered::AuthenticationRequired):
    /// the bank tells the status only with a TAN or an approval; the dialog
    /// is as before. With another [`NotOffered`](crate::NotOffered): the
    /// bank does not offer the query, or not for this account. Otherwise as
    /// [`Bank::instant_status`]. An error says nothing about the payment.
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
    /// if let Ok(reply) = bank.instant_status_without_tan(&credentials, &account, &order_id) {
    ///     println!("{:?}", reply.value().status());
    /// }
    /// # Ok::<(), kontofux_fints_banking::Error>(())
    /// ```
    pub fn instant_status_without_tan(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        order_id: &OrderId,
    ) -> Result<Reply<InstantPaymentStatus>, Error> {
        let start = calls::instant_status(InstantStatus::of(account, order_id).without_tan());
        plan::unattended(self.drive(credentials, start), SegmentId::from_static("HKIPS"))
    }
}
