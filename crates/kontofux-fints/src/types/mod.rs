//! Identifiers and values the protocol defines.
//!
//! Every type here is a validated newtype: construction is the only fallible
//! step, use is not. No third-party type appears in a signature, so this
//! crate's major version is tied to nobody else's (docs/ARCHITECTURE.md §8.1).
//! The values shared with the formats and the bank directory (`Decimal`,
//! `Amount`, `Iban`, `Bic`, `BankCode`, `Date`, …) are those of the family's
//! leaf crate `kontofux-fints-types`, re-exported here (docs/API.md §6).
//!
//! Types that hold personal data (user id, customer id, system id, IBAN,
//! account references) or the application's registration number
//! ([`ProductId`]) have a redacting [`fmt::Debug`] and no [`fmt::Display`];
//! the value is reached through an explicit accessor.
//! [`Pin`] and [`Tan`] additionally erase their memory when dropped.

mod account;
mod protocol;
mod secret;
mod time;

use std::fmt;

pub use kontofux_fints_types::{
    Amount, BankCode, Bic, Currency, Date, Decimal, Iban, InvalidReason, InvalidValue, Time, Timestamp, Weekday,
};

pub use self::account::AccountRef;
pub use self::protocol::{ElementRef, Language, Protocol, SegmentId, TanMethodId};
pub use self::secret::{Pin, Tan};
pub use self::time::VirtualDate;

/// Checks the FinTS format `an` with a maximum length (Formals B.4.1): not
/// empty, at most `max` characters, every character in ISO 8859-1 and not a
/// control character.
pub(crate) fn check_an(what: &'static str, value: &str, max: usize) -> Result<(), InvalidValue> {
    if value.is_empty() {
        return Err(InvalidValue::new(what, InvalidReason::Empty));
    }
    if value.starts_with(' ') || value.ends_with(' ') {
        // [Formals B.4.1] "Alle Daten mit Ausnahme von Binärdaten müssen um
        // führende und nachfolgende Leerzeichen gekürzt werden."
        return Err(InvalidValue::new(what, InvalidReason::InvalidCharacter));
    }
    let mut count = 0usize;
    for c in value.chars() {
        let code = u32::from(c);
        if code < 0x20 || (0x7F..=0x9F).contains(&code) || code > 0xFF {
            return Err(InvalidValue::new(what, InvalidReason::InvalidCharacter));
        }
        count = count.checked_add(1).ok_or(InvalidValue::new(what, InvalidReason::TooLong { max }))?;
    }
    if count > max {
        return Err(InvalidValue::new(what, InvalidReason::TooLong { max }));
    }
    Ok(())
}

/// Defines a string newtype in the FinTS format `an ..max`.
macro_rules! text_value {
    ($(#[$meta:meta])* $name:ident, $what:literal, $max:literal, plain) => {
        text_value!(@common $(#[$meta])* $name, $what, $max);

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_tuple(stringify!($name)).field(&self.0).finish()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
    ($(#[$meta:meta])* $name:ident, $what:literal, $max:literal, redacted) => {
        text_value!(@common $(#[$meta])* $name, $what, $max);

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(<redacted>)"))
            }
        }
    };
    (@common $(#[$meta:meta])* $name:ident, $what:literal, $max:literal) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            #[doc = concat!("Validates a ", $what, ": 1 to ", stringify!($max), " characters of ISO 8859-1, no control characters.")]
            ///
            /// # Errors
            ///
            /// [`InvalidValue`] naming the value if it breaks these rules.
            pub fn new(value: &str) -> Result<Self, InvalidValue> {
                check_an($what, value, $max)?;
                Ok(Self(value.to_owned()))
            }

            /// The value as given to [`Self::new`].
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// A value read tolerantly from a bank's message: too long or in
            /// UTF-8, which the reader reports as a deviation
            /// (docs/ARCHITECTURE.md §14.1).
            pub(crate) fn from_wire(value: String) -> Self {
                Self(value)
            }
        }
    };
}

text_value!(
    /// The user's login at the bank ("Benutzerkennung", format `id`,
    /// Formals B.4.2). Personal data: `Debug` is redacted.
    UserId, "user id", 30, redacted
);
text_value!(
    /// The customer the user acts for ("Kunden-ID"). Many banks use the user
    /// id for both. Personal data: `Debug` is redacted.
    CustomerId, "customer id", 30, redacted
);
text_value!(
    /// The identifier a bank assigns to one installation of a customer
    /// product ("Kundensystem-ID"), obtained by synchronisation (`HKSYN`).
    /// It links dialogs to a device: `Debug` is redacted.
    SystemId, "system id", 30, redacted
);
text_value!(
    /// The identifier of one dialog, assigned by the bank in its answer to
    /// the dialog initialisation (Formals B.5.2).
    DialogId, "dialog id", 30, redacted
);
text_value!(
    /// The registration number Die Deutsche Kreditwirtschaft assigned to the
    /// *application* ("Produktbezeichnung", `an ..25`, Formals C.3.1.3).
    /// The library has none of its own and never supplies a default.
    ///
    /// Not public: `Debug` shows `ProductId(<redacted>)`, there is no
    /// `Display`, errors never repeat it, and a redacted trace shows the
    /// placeholder in `HKVVB`; only [`Self::as_str`] gives the value.
    ProductId, "product id", 25, redacted
);
text_value!(
    /// The name of a TAN medium ("Bezeichnung des TAN-Mediums", `an ..32`),
    /// for example the user's name for a phone or TAN generator.
    TanMediumName, "TAN medium name", 32, redacted
);
text_value!(
    /// A touchdown point ("Aufsetzpunkt", `an ..35`, Formals B.6.3): an
    /// opaque value from the bank that continues a cut response. It is only
    /// valid in the dialog that returned it.
    Touchdown, "touchdown point", 35, redacted
);
text_value!(
    /// Names a SEPA message schema, for example
    /// `urn:iso:std:iso:20022:tech:xsd:pain.001.001.09` ("SEPA Descriptor",
    /// `an ..256`). Banks list the ones they accept in their parameter data.
    SepaDescriptor, "SEPA descriptor", 256, redacted
);

text_value!(
    /// The bank's identifier of an accepted order ("Auftragsidentifikation",
    /// `an ..99`): what a list of orders shows and what a change, a
    /// deletion or a status request of the order names [Messages C.10.2].
    /// Not to be confused with the processing reference of return code 3070
    /// ([`OrderReceipt::processing_reference`](crate::op::OrderReceipt::processing_reference)),
    /// which names no order a later request could act on.
    OrderId, "order id", 99, plain
);
text_value!(
    /// The number a securities order has in the bank's order system
    /// ("Ordernummer", `an ..99`), next to or instead of its
    /// [`OrderId`] [Messages C.4]: "Es muss jedoch eine von beiden belegt
    /// sein".
    OrderNumber, "order number", 99, plain
);
text_value!(
    /// The bank's identifier of an electronic statement document
    /// ("Dokumenten-ID", `an ..256`, `HIEKA` 6, `HIKAU` 3), by which the
    /// document can be fetched again [Messages C.2.1.1.3.6].
    DocumentId, "document id", 256, plain
);

/// Gives the values a bank assigns and the persisted formats keep as text
/// the constructor those formats read them back with.
macro_rules! stored_value {
    ($($name:ident),+) => {
        $(
            impl $name {
                /// A value read back from a persisted form, in every shape
                /// it can have been written in: one of [`Self::new`], or one
                /// a bank sent outside the format (a blank at either end, a
                /// control character, more characters than allowed), which
                /// the tolerant reading of a message keeps as it is
                /// (`from_wire`, docs/ARCHITECTURE.md §14.1). `None` for
                /// what no message can hold: an empty value or a character
                /// outside ISO 8859-1.
                ///
                /// A loader that asked for the format of [`Self::new`]
                /// instead would refuse what the library itself saved, and
                /// with it the whole state of an access.
                pub(crate) fn from_stored(value: String) -> Option<Self> {
                    let held = !value.is_empty() && value.chars().all(|c| u32::from(c) <= 0xFF);
                    held.then_some(Self(value))
                }
            }
        )+
    };
}

stored_value!(SystemId, DialogId, TanMediumName);

/// Identifies one recorded intent (an order a driver keeps in its record)
/// within its access: `Access::orders_in_doubt`, `Access::accepted_orders`
/// and [`Reply::intent`](crate::feedback::Reply::intent) name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IntentId(pub(crate) u64);

impl IntentId {
    /// The number, for display and for the application's own records.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// The longest [`OrderRef`], in characters.
const MAX_ORDER_REF: usize = 64;

/// The application's own name for one order: a database key, a UUID, a
/// counter. The application chooses it and attaches it to an order
/// (`CreditTransfer::with_reference` and the other order operations).
///
/// It is **never sent to the bank** and never interpreted. The library
/// carries it wherever the order goes, so that the application can tell
/// which of *its* payments a stored value is about, also after a crash: on
/// the request ([`OrderIntent::reference`](crate::dialog::OrderIntent::reference)),
/// in a challenge and its persisted form
/// ([`Challenge::reference`](crate::sca::Challenge::reference)) and in the
/// record a driver keeps (`Access::orders_in_doubt`,
/// `Access::accepted_orders`).
///
/// 1 to 64 printable ASCII characters without blanks. It is printed by
/// `Debug` and stored in clear: do not put personal data into it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OrderRef(String);

impl OrderRef {
    /// Validates a reference: 1 to 64 characters, each a printable ASCII
    /// character other than the blank (`!` to `~`).
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(value: &str) -> Result<Self, InvalidValue> {
        const WHAT: &str = "order reference";
        if value.is_empty() {
            return Err(InvalidValue::new(WHAT, InvalidReason::Empty));
        }
        if !value.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(InvalidValue::new(WHAT, InvalidReason::InvalidCharacter));
        }
        if value.len() > MAX_ORDER_REF {
            return Err(InvalidValue::new(WHAT, InvalidReason::TooLong { max: MAX_ORDER_REF }));
        }
        Ok(Self(value.to_owned()))
    }

    /// The reference as given to [`Self::new`].
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OrderRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&UserId> for CustomerId {
    /// The customer id of a user who acts for himself: the same value. Both
    /// identifiers have the same format, so the conversion cannot fail.
    fn from(user: &UserId) -> Self {
        Self(user.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_values_enforce_length_and_character_set() {
        assert!(UserId::new("max.mustermann").is_ok());
        assert_eq!(UserId::new("").unwrap_err().reason(), InvalidReason::Empty);
        assert_eq!(UserId::new(&"x".repeat(31)).unwrap_err().reason(), InvalidReason::TooLong { max: 30 });
        assert_eq!(UserId::new("a\nb").unwrap_err().reason(), InvalidReason::InvalidCharacter);
        assert_eq!(UserId::new("€uro").unwrap_err().reason(), InvalidReason::InvalidCharacter);
        // Latin-1 letters count as one character each.
        assert!(TanMediumName::new(&"ä".repeat(32)).is_ok());
    }

    #[test]
    fn a_stored_value_is_whatever_a_message_can_hold() {
        // In the format, and as the tolerant reading keeps a value outside
        // it: blanks at the ends, a control character, too long.
        for held in ["SYSID0001", "M\u{fc}ller", " padded ", "a\0b", "\u{9f}", &"x".repeat(31)] {
            let stored = SystemId::from_stored(held.to_owned());
            assert_eq!(stored.as_ref().map(SystemId::as_str), Some(held));
        }
        // No element is empty, and none has a character beyond ISO 8859-1.
        for never in ["", "\u{20ac}uro", "a\u{100}"] {
            assert!(SystemId::from_stored(never.to_owned()).is_none(), "{never:?}");
            assert!(DialogId::from_stored(never.to_owned()).is_none(), "{never:?}");
            assert!(TanMediumName::from_stored(never.to_owned()).is_none(), "{never:?}");
        }
    }

    #[test]
    fn an_order_reference_is_short_printable_ascii() {
        let reference = OrderRef::new("payment/2026-000042").unwrap();
        assert_eq!(
            (reference.as_str(), reference.to_string().as_str()),
            ("payment/2026-000042", "payment/2026-000042")
        );
        assert!(OrderRef::new(&"x".repeat(64)).is_ok());
        assert_eq!(OrderRef::new("").unwrap_err().reason(), InvalidReason::Empty);
        assert_eq!(OrderRef::new(&"x".repeat(65)).unwrap_err().reason(), InvalidReason::TooLong { max: 64 });
        for refused in ["two words", "tab\there", "Überweisung", "line\nbreak"] {
            assert_eq!(OrderRef::new(refused).unwrap_err().reason(), InvalidReason::InvalidCharacter, "{refused}");
        }
    }

    #[test]
    fn personal_identifiers_are_redacted_in_debug() {
        let user = UserId::new("secret-login").unwrap();
        assert_eq!(format!("{user:?}"), "UserId(<redacted>)");
        assert_eq!(user.as_str(), "secret-login");
        let iban = Iban::parse("DE89 3704 0044 0532 0130 00").unwrap();
        assert_eq!(format!("{iban:?}"), "Iban(DE…)");
        assert!(!format!("{:?}", AccountRef::sepa(iban, None)).contains("0532"));
    }
}
