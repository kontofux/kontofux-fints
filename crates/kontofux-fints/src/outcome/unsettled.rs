//! A record of orders that is full: never dropped, refused (docs/API.md §3.5).

use std::fmt;

/// The record of the access holds as many orders as
/// [`Limits::max_order_records`](crate::limits::Limits::max_order_records)
/// allows ([`Error::OrdersUnsettled`](crate::Error::OrdersUnsettled)). The
/// new order was not sent.
///
/// The record never drops an order: an accepted order stays until the
/// application has taken note of it (`Access::acknowledge`), an order in
/// doubt until the user found out what became of it (`Access::resolve`).
/// Do either, then submit the order again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsettled {
    accepted: usize,
    in_doubt: usize,
    limit: usize,
}

impl Unsettled {
    /// The record holds `accepted` accepted and `in_doubt` uncertain orders
    /// against a capacity of `limit`: for a layer above the drivers that
    /// refuses an order before it reaches them (the convenience crate's
    /// `prepare_*` calls).
    pub fn new(accepted: usize, in_doubt: usize, limit: usize) -> Self {
        Self { accepted, in_doubt, limit }
    }

    /// The accepted orders the application has not acknowledged.
    pub fn accepted(&self) -> usize {
        self.accepted
    }

    /// The orders in doubt the user has not resolved.
    pub fn in_doubt(&self) -> usize {
        self.in_doubt
    }

    /// The limit of the record.
    pub fn limit(&self) -> usize {
        self.limit
    }
}

impl fmt::Display for Unsettled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the record holds {} accepted and {} uncertain orders (limit {}): acknowledge or resolve them first",
            self.accepted, self.in_doubt, self.limit
        )
    }
}
