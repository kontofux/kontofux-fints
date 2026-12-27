//! The direct debits booked on the user's accounts that the mock bank takes
//! back (`HKDSB`, `HKDSW`) [Messages C.10.2.5.2, C.10.2.5.3].

use kontofux_fints::types::{Amount, Date, Iban};

use super::scenario::Scenario;

/// A direct debit booked on one of the user's accounts that can be returned
/// (`HIDSB`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockReturnableDebit {
    pub(crate) account: Iban,
    pub(crate) booked: Date,
    pub(crate) amount: Amount,
    pub(crate) creditor_name: String,
    pub(crate) creditor_iban: Iban,
    pub(crate) order_id: Option<String>,
    pub(crate) end_to_end_id: Option<String>,
    pub(crate) mandate_id: Option<String>,
    pub(crate) creditor_id: Option<String>,
    pub(crate) purpose: Option<String>,
    pub(crate) returned: Option<Date>,
    pub(crate) expired: bool,
}

impl MockReturnableDebit {
    /// A debit of `amount` booked on the user's `account` on `booked` for
    /// the creditor `name` with the account `creditor`; the bank gives it
    /// the id `order_id`.
    pub fn new(account: Iban, order_id: &str, booked: Date, amount: Amount, name: &str, creditor: Iban) -> Self {
        Self {
            account,
            booked,
            amount,
            creditor_name: name.to_owned(),
            creditor_iban: creditor,
            order_id: Some(order_id.to_owned()),
            end_to_end_id: None,
            mandate_id: None,
            creditor_id: None,
            purpose: None,
            returned: None,
            expired: false,
        }
    }

    /// The bank lists the debit without an id ("Auftragsidentifikation" is
    /// optional).
    #[must_use]
    pub fn without_order_id(mut self) -> Self {
        self.order_id = None;
        self
    }

    /// The references of the debit: end-to-end id, mandate and creditor
    /// identifier.
    #[must_use]
    pub fn references(mut self, end_to_end_id: &str, mandate_id: &str, creditor_id: &str) -> Self {
        self.end_to_end_id = Some(end_to_end_id.to_owned());
        self.mandate_id = Some(mandate_id.to_owned());
        self.creditor_id = Some(creditor_id.to_owned());
        self
    }

    /// The purpose of the debit.
    #[must_use]
    pub fn purpose(mut self, purpose: &str) -> Self {
        self.purpose = Some(purpose.to_owned());
        self
    }

    /// The debit was returned on `date` ("Widerrufen" = J).
    #[must_use]
    pub fn returned_on(mut self, date: Date) -> Self {
        self.returned = Some(date);
        self
    }

    /// The bank lists the debit, but refuses its return because the period
    /// has passed (9010 "Rückgabefrist überschritten").
    #[must_use]
    pub fn expired(mut self) -> Self {
        self.expired = true;
        self
    }
}

/// How the mock bank takes back direct debits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct MockReturns {
    pub(crate) debits: Vec<MockReturnableDebit>,
    pub(crate) needs_order_data: bool,
    pub(crate) price: Option<Amount>,
    pub(crate) period_allowed: bool,
}

impl Scenario {
    /// A direct debit booked on the user's account, which `HKDSB` lists and
    /// `HKDSW` returns (default: none).
    #[must_use]
    pub fn returnable_debit(mut self, debit: MockReturnableDebit) -> Self {
        self.returns.debits.push(debit);
        self
    }

    /// Whether the bank identifies a debit to return by its data ("Senden
    /// der Auftragsdaten erforderlich" of `HIDSWS`; default: no, by its id).
    #[must_use]
    pub fn debit_return_needs_order_data(mut self, needed: bool) -> Self {
        self.returns.needs_order_data = needed;
        self
    }

    /// What a return costs ("Rückgabepreis" of `HIDSWS`; default: not
    /// said).
    #[must_use]
    pub fn debit_return_price(mut self, price: Amount) -> Self {
        self.returns.price = Some(price);
        self
    }

    /// Whether the list of returnable debits may be limited to a period
    /// ("Zeitraum möglich" of `HIDSBS`; default: no).
    #[must_use]
    pub fn returnable_debits_period(mut self, allowed: bool) -> Self {
        self.returns.period_allowed = allowed;
        self
    }
}
