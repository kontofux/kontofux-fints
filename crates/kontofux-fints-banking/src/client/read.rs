//! The async twin of [`crate::blocking`]'s read: the same calls with `async`.

use kontofux_fints::client::{Store, Transport};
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
    /// The async twin of [`blocking::Bank::accounts`](crate::blocking::Bank::accounts).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn accounts(&mut self, credentials: &Credentials) -> Stepped<Vec<Account>, Accounts> {
        let start = calls::accounts(self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::recipient_accounts`](crate::blocking::Bank::recipient_accounts).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn recipient_accounts(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<RecipientAccount>, RecipientAccounts> {
        let start = internal::recipient_accounts(account, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::balance`](crate::blocking::Bank::balance).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn balance(&mut self, credentials: &Credentials, account: &Account) -> Stepped<Balances, Balance> {
        self.drive(credentials, calls::balance(account)).await
    }

    /// The async twin of [`blocking::Bank::transactions`](crate::blocking::Bank::transactions).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn transactions(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        period: Period,
    ) -> Stepped<Transactions, Statement> {
        let bounds = (self.facade.today(), self.max_pages(), &self.facade.limits);
        let start = collect::transactions(self.access.state(), bounds, account, period);
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::transactions_with_pending`](crate::blocking::Bank::transactions_with_pending).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn transactions_with_pending(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        period: Period,
    ) -> Stepped<Transactions, Statement> {
        let bounds = (self.facade.today(), self.max_pages(), &self.facade.limits);
        let start = collect::transactions_with_pending(self.access.state(), bounds, account, period);
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::pending_transactions`](crate::blocking::Bank::pending_transactions).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn pending_transactions(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Transactions, PendingTransactions> {
        let start = pending::pending_transactions(account, &self.facade.limits, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::statement_overview`](crate::blocking::Bank::statement_overview).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn statement_overview(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Vec<StatementSummary>, StatementOverview> {
        let start = calls::statement_overview(account, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::statement_documents`](crate::blocking::Bank::statement_documents).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn statement_documents(
        &mut self,
        credentials: &Credentials,
        account: &Account,
    ) -> Stepped<Documents, ElectronicStatements> {
        let start = documents::statement_documents(account, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::acknowledge_documents`](crate::blocking::Bank::acknowledge_documents).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn acknowledge_documents(
        &mut self,
        credentials: &Credentials,
        documents: &Documents,
    ) -> Result<Reply<()>, Error> {
        let start: Option<plan::Start<AcknowledgeStatements>> =
            documents::acknowledgement(documents, self.facade.exchanges())?;
        match start {
            Some(start) => plan::settled(self.drive(credentials, Ok(start)).await),
            None => Ok(Reply::new(())),
        }
    }

    /// The async twin of [`blocking::Bank::holdings`](crate::blocking::Bank::holdings).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn holdings(&mut self, credentials: &Credentials, depot: &Account) -> Stepped<Holdings, DepotStatement> {
        let start = securities::holdings(depot, self.facade.limits.clone(), self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::depot_transactions`](crate::blocking::Bank::depot_transactions).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn depot_transactions(
        &mut self,
        credentials: &Credentials,
        depot: &Account,
        period: Period,
    ) -> Stepped<DepotActivity, DepotTransactions> {
        let start = securities::depot_transactions(depot, period, self.facade.limits.clone(), self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::securities_orders`](crate::blocking::Bank::securities_orders).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn securities_orders(
        &mut self,
        credentials: &Credentials,
        depot: &Account,
    ) -> Stepped<Vec<SecuritiesOrderState>, SecuritiesOrders> {
        let start = securities::securities_orders(self.access.state(), depot, self.max_pages());
        self.drive(credentials, start).await
    }

    /// The async twin of [`blocking::Bank::instant_status`](crate::blocking::Bank::instant_status).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn instant_status(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        order_id: &OrderId,
    ) -> Stepped<InstantPaymentStatus, InstantStatus> {
        self.drive(credentials, calls::instant_status(InstantStatus::of(account, order_id))).await
    }

    /// The async twin of [`blocking::Bank::instant_status_without_tan`](crate::blocking::Bank::instant_status_without_tan).
    ///
    /// # Errors
    ///
    /// As there.
    pub async fn instant_status_without_tan(
        &mut self,
        credentials: &Credentials,
        account: &Account,
        order_id: &OrderId,
    ) -> Result<Reply<InstantPaymentStatus>, Error> {
        let start = calls::instant_status(InstantStatus::of(account, order_id).without_tan());
        plan::unattended(self.drive(credentials, start).await, SegmentId::from_static("HKIPS"))
    }
}
