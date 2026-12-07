//! The fixed world of the golden exchanges, as
//! `crates/kontofux-fints/tests/conformance/support/fixture.rs` defines it
//! and `crates/kontofux-fints/tests/vectors/README.md` describes it: bank
//! `280:12345678`, user `testuser`, PIN `12345`, TAN `123456`, 4 December
//! 2026 12:00:00 and a fresh entropy sequence 0, 1, 2, … per dialog. Only
//! in this world do the engine's requests match the vectors, and with them
//! the vectors' answers.

use kontofux_fints::env::{Entropy, EntropyError, Env};
use kontofux_fints::payload::SepaDocument;
use kontofux_fints::sca::Credentials;
use kontofux_fints::setup::{Product, Setup};
use kontofux_fints::types::{
    AccountRef, BankCode, Bic, Date, Iban, Pin, ProductId, SepaDescriptor, Tan, Time, Timestamp, UserId,
};

/// The access of every golden exchange.
pub fn setup() -> Setup {
    let bank = BankCode::germany("12345678").expect("bank code");
    let product = Product::new(ProductId::new("EXAMPLEPRODUCT").expect("product id"), "1.0").expect("product");
    Setup::builder(bank, UserId::new("testuser").expect("user")).product(product).build().expect("setup")
}

/// The PIN.
pub fn credentials() -> Credentials {
    Credentials::from(Pin::new("12345".to_owned()))
}

/// The TAN.
pub fn tan() -> Tan {
    Tan::new("123456".to_owned())
}

/// The user's account: IBAN and BIC.
pub fn account() -> AccountRef {
    let iban = Iban::parse("DE89370400440532013000").expect("IBAN");
    AccountRef::sepa(iban, Some(Bic::parse("TESTDEFFXXX").expect("BIC")))
}

/// The pain.001 document of the payment exchanges.
pub fn document() -> SepaDocument {
    const DOCUMENT: &[u8] =
        b"<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09\"><CstmrCdtTrfInitn/></Document>";
    SepaDocument::new(descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09"), DOCUMENT.to_vec())
}

/// A SEPA descriptor.
pub fn descriptor(urn: &str) -> SepaDescriptor {
    SepaDescriptor::new(urn).expect("descriptor")
}

/// A calendar day.
pub fn date(year: u16, month: u8, day: u8) -> Date {
    Date::new(year, month, day).expect("date")
}

/// Entropy that yields 0, 1, 2, … (wrapping), one sequence per dialog.
#[derive(Debug, Default)]
pub struct SequenceEntropy {
    next: u8,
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

/// The environment of the golden exchanges: the fixed clock and `entropy`.
pub fn env(entropy: &mut SequenceEntropy) -> Env<'_> {
    let now = Timestamp::new(date(2026, 12, 4), Time::new(12, 0, 0).expect("time"));
    Env::new(now, entropy)
}

/// Small limits for the wire and message targets, so that a bound is
/// reachable by a fuzz input.
pub fn wire_limits() -> kontofux_fints::limits::Limits {
    let mut limits = kontofux_fints::limits::Limits::default();
    limits = limits.with_max_segments(64);
    limits = limits.with_max_elements(4_096);
    limits = limits.with_max_binary_len(1 << 16);
    limits = limits.with_max_message_len(1 << 20);
    limits
}
