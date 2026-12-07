//! The securities business of the mock bank [Messages C.4]: depots with
//! their holdings (MT 535) and transactions (MT 536), the orders the bank
//! holds ([`book::SecuritiesBook`]), its important information, and what
//! its parameter data let the customer choose.
//!
//! What the mock bank does (`handlers::securities`):
//!
//! - `HKWPD`, `HKWDU`: the depot's pages, each but the last with 3040 and a
//!   touchdown point [Formals B.6.3]; 3010 without data; 9210 for an
//!   account that is not a depot of the scenario.
//! - `HKWPO`: with [`Scenario::important_information`], an order that does
//!   not name that version is held back: 3060, `HIWPO` with "Erneutes Senden
//!   erforderlich" `J`, an Auftragsidentifikation and the information, and
//!   nothing executed; a confirmation with that identifier and the version
//!   is executed (the ledger records it once) and answered with 0010 and
//!   `HIWPO` status 1. Without it, every order is executed at once. Like
//!   every order, it is checked only once it is authorised: the 3060
//!   answers the TAN, not the first submission (the securities processor,
//!   "WP-Abwickler", answers the orders it receives [Messages C.4
//!   "Angemessenheit"]).
//! - `HKWSO`: one `HIWSO` per order of the depot, the scenario's and the
//!   ones executed since, with a copy of the order (`:23G:NEWM/COPY`) where
//!   asked for and the bank has its MT 502.
//! - `HKWOA`, `HKWPS`: 9010 for an unknown order or one that is not
//!   changeable; otherwise executed, status 4 or 5, which the order keeps.

pub(crate) mod book;

use kontofux_fints::types::{Date, Iban};
use kontofux_fints::v3::segment::business::securities::OrderStatus;

use super::account::MockAccount;
use super::scenario::Scenario;

/// A depot of the user at the mock bank: an account of the user parameter
/// data (not of the SEPA list) with what it holds and what moved in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockDepot {
    pub(crate) account: Iban,
    pub(crate) holdings: Vec<Vec<u8>>,
    pub(crate) transactions: Vec<Vec<u8>>,
}

impl MockDepot {
    /// A depot whose national number is the account number of `account`
    /// (its last ten digits), without holdings or transactions: the bank
    /// answers 3010.
    pub fn new(account: Iban) -> Self {
        Self { account, holdings: Vec::new(), transactions: Vec::new() }
    }

    /// The statement of holdings (MT 535) as the bank cuts it: one
    /// fragment per page, joined in order by the client.
    #[must_use]
    pub fn holdings(mut self, pages: Vec<Vec<u8>>) -> Self {
        self.holdings = pages;
        self
    }

    /// The statement of transactions (MT 536), one fragment per page.
    #[must_use]
    pub fn transactions(mut self, pages: Vec<Vec<u8>>) -> Self {
        self.transactions = pages;
        self
    }

    /// The depot's account.
    pub fn account(&self) -> &Iban {
        &self.account
    }

    /// The holdings as a client must end up with them: the pages joined.
    pub fn holdings_document(&self) -> Vec<u8> {
        self.holdings.concat()
    }

    /// The transactions as a client must end up with them.
    pub fn transactions_document(&self) -> Vec<u8> {
        self.transactions.concat()
    }
}

/// A securities order the bank holds: listed by `HKWSO`, changed by
/// `HKWOA`, cancelled by `HKWPS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockSecuritiesOrder {
    pub(crate) depot: Iban,
    pub(crate) order_id: String,
    pub(crate) order_number: Option<String>,
    pub(crate) status: OrderStatus,
    pub(crate) changeable: bool,
    pub(crate) document: Option<Vec<u8>>,
}

impl MockSecuritiesOrder {
    /// An order of `depot` under `order_id` in `status`, changeable.
    pub fn new(depot: Iban, order_id: &str, status: OrderStatus) -> Self {
        Self { depot, order_id: order_id.to_owned(), order_number: None, status, changeable: true, document: None }
    }

    /// The order's MT 502, of which the bank returns a copy where `HKWSO`
    /// asks for it ("Orderauskunft gewünscht"); without it the state comes
    /// without a copy.
    #[must_use]
    pub fn document(mut self, mt502: Vec<u8>) -> Self {
        self.document = Some(mt502);
        self
    }

    /// The order's Ordernummer.
    #[must_use]
    pub fn number(mut self, order_number: &str) -> Self {
        self.order_number = Some(order_number.to_owned());
        self
    }

    /// The order can no longer be changed or cancelled ("Order änderbar"
    /// `N`); a change or cancellation is refused with 9010.
    #[must_use]
    pub fn not_changeable(mut self) -> Self {
        self.changeable = false;
        self
    }

    /// The order's id.
    pub fn order_id(&self) -> &str {
        &self.order_id
    }
}

/// The bank's current important information: general information of
/// `date` in `version` with its `notice` [Messages D "Wichtige
/// Informationen"].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockImportantInformation {
    pub(crate) date: Date,
    pub(crate) version: u16,
    pub(crate) notice: String,
}

impl MockImportantInformation {
    /// General information of `date` in `version` (at most 999).
    pub fn new(date: Date, version: u16, notice: &str) -> Self {
        Self { date, version, notice: notice.to_owned() }
    }
}

/// Whether `account` is one of the scenario's depots.
pub(crate) fn is_depot(scenario: &Scenario, account: &Iban) -> bool {
    scenario.securities.depots.iter().any(|depot| &depot.account == account)
}

/// "Kontoart" of an account in the user parameter data [Formals E.3]: 50
/// (Depot) for a depot, 1 (Kontokorrent) otherwise.
pub(crate) fn account_kind(depot: bool) -> u64 {
    if depot { 50 } else { 1 }
}

/// The securities part of a [`Scenario`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct MockSecurities {
    pub(crate) depots: Vec<MockDepot>,
    pub(crate) orders: Vec<MockSecuritiesOrder>,
    pub(crate) information: Option<MockImportantInformation>,
    pub(crate) currency_selectable: bool,
    pub(crate) clearing_account_required: bool,
    pub(crate) order_copies: bool,
}

impl Scenario {
    /// A depot of the user (default: none). Its account is added to the
    /// user parameter data as a depot ("not SEPA", product "Depot"), unless
    /// the scenario has an account with that IBAN already. The user
    /// parameter data list a depot with "Kontoart" 50 and without IBAN, and
    /// permit the securities transactions on depots only, and only them
    /// there [Formals E.3].
    #[must_use]
    pub fn depot(mut self, depot: MockDepot) -> Self {
        if !self.accounts.iter().any(|account| account.iban == depot.account) {
            let account = MockAccount::new(depot.account.clone(), crate::fixtures::HOLDER).not_sepa();
            self.accounts.push(account.product_name("Depot"));
        }
        self.securities.depots.push(depot);
        self
    }

    /// An order the bank holds (default: none).
    #[must_use]
    pub fn securities_order(mut self, order: MockSecuritiesOrder) -> Self {
        self.securities.orders.push(order);
        self
    }

    /// The bank's important information: "Wichtige Informationen
    /// verpflichtend" `J` in its parameters, and orders that do not name
    /// this version are held back (3060) [Messages C.4 "Angemessenheit"]
    /// (default: none, not mandatory).
    #[must_use]
    pub fn important_information(mut self, information: MockImportantInformation) -> Self {
        self.securities.information = Some(information);
        self
    }

    /// Whether the customer may choose the currency of the depot statement
    /// ("Währung der Depotaufstellung wählbar", default: no). The price
    /// quality is always selectable, the number of entries never.
    #[must_use]
    pub fn depot_currency_selectable(mut self, selectable: bool) -> Self {
        self.securities.currency_selectable = selectable;
        self
    }

    /// Whether an order must name its clearing account
    /// ("Verrechnungskonto verpflichtend", default: no).
    #[must_use]
    pub fn clearing_account_required(mut self, required: bool) -> Self {
        self.securities.clearing_account_required = required;
        self
    }

    /// Whether `HKWSO` may ask for order copies ("Orderauskunft gewünscht
    /// erlaubt", default: no).
    #[must_use]
    pub fn order_copies_allowed(mut self, allowed: bool) -> Self {
        self.securities.order_copies = allowed;
        self
    }
}
