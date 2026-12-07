//! The fixed world of the golden exchanges: one synthetic bank and user, a
//! fixed clock and a deterministic entropy source. `tests/vectors/README.md`
//! describes the same values for the vector files.

use kontofux_fints::dialog::{Anonymous, Authenticated, End, Exec, Flow, Open, Operation};
use kontofux_fints::env::{Entropy, EntropyError, Env};
use kontofux_fints::sca::Credentials;
use kontofux_fints::setup::{Product, Setup};
use kontofux_fints::types::{BankCode, Date, Pin, ProductId, Tan, Time, Timestamp, UserId};

/// The bank code of the synthetic bank.
pub const BANK_CODE: &str = "12345678";
/// User and customer id.
pub const USER: &str = "testuser";
/// The PIN (synthetic).
pub const PIN: &str = "12345";
/// The TAN the user enters.
pub const TAN: &str = "123456";
/// The system id the bank assigns in the synchronisation.
pub const SYSTEM_ID: &str = "SYSID0001";

/// The access of every exchange: bank `280:12345678`, user `testuser`,
/// product `EXAMPLEPRODUCT` version `1.0`, language and protocol left to
/// the defaults.
pub fn setup() -> Setup {
    Setup::builder(BankCode::germany(BANK_CODE).unwrap(), UserId::new(USER).unwrap())
        .product(Product::new(ProductId::new("EXAMPLEPRODUCT").unwrap(), "1.0").unwrap())
        .build()
        .unwrap()
}

/// The PIN as credentials.
pub fn credentials() -> Credentials {
    Credentials::from(Pin::new(PIN.to_owned()))
}

/// The keys every flow of the exchanges reads its answer with: the
/// credentials in an authenticated dialog, nothing in an anonymous one
/// ([`Flow::Keys`]).
pub trait Keyed: Flow {
    /// The keys of the flow, from the exchanges' credentials.
    fn keys(credentials: &Credentials) -> Self::Keys<'_>;
}

impl Keyed for Open<Anonymous> {
    fn keys(_: &Credentials) {}
}

impl Keyed for End<Anonymous> {
    fn keys(_: &Credentials) {}
}

impl Keyed for Open<Authenticated> {
    fn keys(credentials: &Credentials) -> &Credentials {
        credentials
    }
}

impl<O: Operation> Keyed for Exec<O> {
    fn keys(credentials: &Credentials) -> &Credentials {
        credentials
    }
}

impl Keyed for End<Authenticated> {
    fn keys(credentials: &Credentials) -> &Credentials {
        credentials
    }
}

/// The TAN.
pub fn tan() -> Tan {
    Tan::new(TAN.to_owned())
}

/// The clock of every exchange: 4 December 2026, 12:00:00.
pub fn now() -> Timestamp {
    Timestamp::new(Date::new(2026, 12, 4).unwrap(), Time::new(12, 0, 0).unwrap())
}

/// Entropy that yields the bytes 0, 1, 2, … (wrapping), one dialog per
/// instance. With the rule of `kontofux_fints::security` the n-th signed
/// message of a dialog (from 0) gets the control reference
/// `1 + u32::from_be_bytes([4n, 4n+1, 4n+2, 4n+3])`: 66052, 67438088,
/// 134810124, 202182160.
#[derive(Debug, Default)]
pub struct SequenceEntropy {
    next: u8,
}

impl SequenceEntropy {
    /// A fresh sequence, starting at 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many bytes were drawn (modulo 256).
    pub fn drawn(&self) -> u8 {
        self.next
    }
}

impl Entropy for SequenceEntropy {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
        for byte in buffer {
            *byte = self.next;
            self.next = self.next.wrapping_add(1);
        }
        Ok(())
    }
}

/// An environment with the fixed clock and `entropy`.
pub fn env(entropy: &mut SequenceEntropy) -> Env<'_> {
    Env::new(now(), entropy)
}
