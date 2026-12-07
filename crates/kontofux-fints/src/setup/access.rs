//! The identity of one access ([`AccessId`]) and its canonical bytes.

use crate::text::{from_latin1, push_prefixed, take_prefixed, to_latin1};
use crate::types::{BankCode, CustomerId, InvalidReason, InvalidValue, UserId};

/// The identity of one access: the bank, the user and the customer the user
/// acts for.
///
/// Everything long-lived belongs to exactly one access and is bound to this
/// value: a dialog, a continuation, the
/// [`AccessState`](crate::state::AccessState) and the record a store keeps
/// (docs/ARCHITECTURE.md §11.1). Whatever is used with a [`Setup`](super::Setup) of another
/// access is refused with [`Error::WrongAccess`](crate::Error::WrongAccess)
/// before anything is sent, so that one bank's system id and parameter data
/// are never sent to, or trusted for, another.
///
/// A customer id that was not given is the user id: both spellings are the
/// same access. `Debug` shows the bank and redacts user and customer.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AccessId {
    bank: BankCode,
    user: UserId,
    /// The customer id in effect.
    customer: CustomerId,
}

impl AccessId {
    /// The access of `user` at `bank`, acting for `customer` (default: for
    /// himself).
    pub fn new(bank: BankCode, user: UserId, customer: Option<CustomerId>) -> Self {
        let customer = customer.unwrap_or_else(|| CustomerId::from(&user));
        Self { bank, user, customer }
    }

    /// The bank.
    pub fn bank(&self) -> &BankCode {
        &self.bank
    }

    /// The user.
    pub fn user(&self) -> &UserId {
        &self.user
    }

    /// The customer id in effect: the user id where none was given.
    pub fn customer(&self) -> &CustomerId {
        &self.customer
    }

    /// The canonical form: equal for equal accesses, different for different
    /// ones, stable across releases, and at most 95 bytes long. A store may
    /// use it (or an encoding of it) as the key of the record it keeps for
    /// the access.
    ///
    /// **Contains the user's login**, which is personal data.
    ///
    /// Layout: country code (`u16`, big-endian), then bank code, user id and
    /// customer id, each as one length byte followed by its characters in
    /// ISO 8859-1.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Self::MAX_BYTES);
        out.extend_from_slice(&self.bank.country().to_be_bytes());
        for text in [self.bank.code(), self.user.as_str(), self.customer.as_str()] {
            // Validated on construction: at most 30 characters, all of them
            // in ISO 8859-1. Should that ever not hold, the canonical form
            // is one that `from_bytes` refuses.
            match to_latin1(text) {
                Ok(bytes) => push_prefixed(&mut out, &bytes),
                Err(_) => push_prefixed(&mut out, &[0; 255]),
            }
        }
        out
    }

    /// The length of the longest canonical form.
    pub const MAX_BYTES: usize = 2 + 3 * (1 + 30);

    /// Reads the canonical form. The input is untrusted: every value is
    /// validated again and nothing may follow the last one.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, InvalidValue> {
        const WHAT: &str = "access id";
        let malformed = || InvalidValue::new(WHAT, InvalidReason::WrongLength);
        let text = |input: &mut &[u8]| take_prefixed(input).map(from_latin1);

        let (country, mut rest) = bytes.split_first_chunk::<2>().ok_or_else(malformed)?;
        let bank = BankCode::new(u16::from_be_bytes(*country), &text(&mut rest).ok_or_else(malformed)?)?;
        let user = UserId::new(&text(&mut rest).ok_or_else(malformed)?)?;
        let customer = CustomerId::new(&text(&mut rest).ok_or_else(malformed)?)?;
        if !rest.is_empty() {
            return Err(malformed());
        }
        Ok(Self { bank, user, customer })
    }
}
