//! Checks an implementor runs in its own tests: that a store or a
//! transport keeps the contract the drivers rely on
//! (`../kontofux-fints/docs/API.md` §8).
//!
//! The guarantees of the record of orders rest on the store's
//! compare-and-swap and durability, and on the transport's
//! `Delivery::NotSent` being certain and on it never sending a request
//! twice. Nothing in the drivers can check either from above, so every
//! implementation runs these checks:
//!
//! | You implement | Run |
//! |---|---|
//! | `kontofux_fints::blocking::Store` | [`store_contract`] |
//! | `kontofux_fints::client::Store` | [`store_contract_async`], awaited in the store's runtime |
//! | `kontofux_fints::blocking::Transport` | `transport_contract` (feature `transport-contract`) |
//! | `kontofux_fints::client::Transport` | `transport_contract_async` (feature `transport-contract`) |
//!
//! Each returns the first rule the implementation breaks as a
//! [`Violation`].

mod store;
#[cfg(feature = "transport-contract")]
mod transport;

use std::fmt;

pub use self::store::{store_contract, store_contract_async};
#[cfg(feature = "transport-contract")]
pub use self::transport::{Endpoint, transport_contract, transport_contract_async};

/// A rule of a contract that an implementation broke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    rule: &'static str,
    found: String,
}

impl Violation {
    pub(crate) fn new(rule: &'static str, found: impl Into<String>) -> Self {
        Self { rule, found: found.into() }
    }

    /// The rule, as the contract states it.
    pub fn rule(&self) -> &'static str {
        self.rule
    }

    /// What the check found instead.
    pub fn found(&self) -> &str {
        &self.found
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "contract broken: {}; found: {}", self.rule, self.found)
    }
}

impl std::error::Error for Violation {}
