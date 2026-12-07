//! The standing orders the mock bank holds (`HICDB`) [Messages C.10.2.3.4].

use kontofux_fints::op::StandingOrderSchedule;
use kontofux_fints::payload::SepaDocument;
use kontofux_fints::types::{Amount, Date, Iban};

/// A standing order the bank holds, listed as it would be executed next.
///
/// By default the bank lists it as changeable, suspendable and deletable
/// ("Auftrag änderbar/aussetzbar/löschbar" = J) and not suspended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockStandingOrder {
    pub(crate) account: Iban,
    pub(crate) order_id: String,
    pub(crate) document: SepaDocument,
    pub(crate) schedule: StandingOrderSchedule,
    pub(crate) suspension: Option<MockSuspension>,
    pub(crate) changeable: Option<bool>,
    pub(crate) suspendable: Option<bool>,
    pub(crate) deletable: Option<bool>,
}

impl MockStandingOrder {
    /// A standing order of `account` with the bank's id `order_id` (empty:
    /// listed without "Auftragsidentifikation")
    /// ("Auftragsidentifikation").
    pub fn new(account: Iban, order_id: &str, document: SepaDocument, schedule: StandingOrderSchedule) -> Self {
        Self {
            account,
            order_id: order_id.to_owned(),
            document,
            schedule,
            suspension: None,
            changeable: Some(true),
            suspendable: Some(true),
            deletable: Some(true),
        }
    }

    /// The order is suspended as `suspension` says ("Aussetzung").
    #[must_use]
    pub fn suspended(mut self, suspension: MockSuspension) -> Self {
        self.suspension = Some(suspension);
        self
    }

    /// What the bank lists as "Auftrag änderbar"; `None` leaves the element
    /// out. The bank declines a change of an order it lists as not
    /// changeable with 9010 [Messages C.10.2.3.2].
    #[must_use]
    pub fn changeable(mut self, changeable: Option<bool>) -> Self {
        self.changeable = changeable;
        self
    }

    /// What the bank lists as "Auftrag aussetzbar"; `None` leaves it out.
    #[must_use]
    pub fn suspendable(mut self, suspendable: Option<bool>) -> Self {
        self.suspendable = suspendable;
        self
    }

    /// What the bank lists as "Auftrag löschbar"; `None` leaves it out. The
    /// bank declines deleting an order it lists as not deletable with 9010.
    #[must_use]
    pub fn deletable(mut self, deletable: Option<bool>) -> Self {
        self.deletable = deletable;
        self
    }

    /// The bank's id of the order.
    pub fn order_id(&self) -> &str {
        &self.order_id
    }

    /// The account the order debits.
    pub fn account(&self) -> &Iban {
        &self.account
    }

    /// The order's pain.001 document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }

    /// When the order is executed.
    pub fn schedule(&self) -> &StandingOrderSchedule {
        &self.schedule
    }
}

/// A suspension as the bank lists it ("Aussetzung") [Messages D,
/// "Aussetzung"]: by dates or by a count, optionally every year, optionally
/// with another amount in the meantime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockSuspension {
    pub(crate) yearly: bool,
    pub(crate) from: Option<Date>,
    pub(crate) until: Option<Date>,
    pub(crate) count: Option<u8>,
    pub(crate) amount: Option<Amount>,
}

impl MockSuspension {
    /// Suspended from `from` up to and including `until`.
    pub fn between(from: Date, until: Date) -> Self {
        Self { yearly: false, from: Some(from), until: Some(until), count: None, amount: None }
    }

    /// Suspended for the next `count` executions.
    pub fn next(count: u8) -> Self {
        Self { yearly: false, from: None, until: None, count: Some(count), amount: None }
    }

    /// Every year again.
    #[must_use]
    pub fn yearly(mut self) -> Self {
        self.yearly = true;
        self
    }

    /// Executed with `amount` instead of not at all.
    #[must_use]
    pub fn with_amount(mut self, amount: Amount) -> Self {
        self.amount = Some(amount);
        self
    }
}
