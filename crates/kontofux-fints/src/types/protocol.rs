//! Protocol identifiers: TAN methods, segments, elements, versions and
//! dialog languages.

use std::fmt;

use super::{InvalidReason, InvalidValue};

/// The security function that names a TAN method for a dialog
/// ("Sicherheitsfunktion, kodiert", PINTAN B.1): 999 is the one-step
/// procedure, 900 to 997 are the two-step procedures a bank defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TanMethodId(u16);

impl TanMethodId {
    /// The one-step procedure. It cannot provide strong customer
    /// authentication and is used for bootstrap and PIN/TAN management.
    pub const ONE_STEP: Self = Self(999);

    /// Accepts 900 to 997 and 999.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(code: u16) -> Result<Self, InvalidValue> {
        if (900..=997).contains(&code) || code == 999 {
            Ok(Self(code))
        } else {
            Err(InvalidValue::new("TAN method id", InvalidReason::OutOfRange))
        }
    }

    /// The numeric code.
    pub fn get(self) -> u16 {
        self.0
    }

    /// Whether this is one of the two-step procedures (900 to 997).
    pub fn is_two_step(self) -> bool {
        self != Self::ONE_STEP
    }
}

impl fmt::Display for TanMethodId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The identifier of a segment kind, for example `HKSAL`: three to six upper
/// case letters or digits, stored inline.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SegmentId {
    bytes: [u8; 6],
    len: u8,
}

impl SegmentId {
    #[allow(clippy::arithmetic_side_effects, reason = "the index stays below the length, at most 6")]
    const fn parse(id: &str) -> Option<Self> {
        let source = id.as_bytes();
        if source.len() < 3 || source.len() > 6 {
            return None;
        }
        let mut bytes = [0u8; 6];
        let mut i = 0;
        while i < source.len() {
            // The loop condition and the length check above bound both indexes.
            #[allow(clippy::indexing_slicing)]
            let b = source[i];
            if !(b.is_ascii_uppercase() || b.is_ascii_digit()) {
                return None;
            }
            #[allow(clippy::indexing_slicing)]
            {
                bytes[i] = b;
            }
            i += 1;
        }
        Some(Self { bytes, len: source.len() as u8 })
    }

    /// Validates a segment identifier received at run time.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(id: &str) -> Result<Self, InvalidValue> {
        match Self::parse(id) {
            Some(id) => Ok(id),
            None => Err(InvalidValue::new("segment id", InvalidReason::InvalidCharacter)),
        }
    }

    /// A segment identifier from a literal, for constants.
    ///
    /// # Panics
    ///
    /// If `id` is not a valid identifier. In a `const` this is a compile
    /// error. Use [`Self::new`] for anything that is not a literal.
    // The one deliberate panic of the crate: it validates literals, and in a
    // `const` it fires at compile time.
    #[allow(clippy::panic)]
    pub const fn from_static(id: &'static str) -> Self {
        match Self::parse(id) {
            Some(id) => id,
            None => panic!("invalid segment identifier literal"),
        }
    }

    /// The identifier as text.
    pub fn as_str(&self) -> &str {
        self.bytes.get(..usize::from(self.len)).and_then(|bytes| std::str::from_utf8(bytes).ok()).unwrap_or_default()
    }
}

impl fmt::Debug for SegmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SegmentId({})", self.as_str())
    }
}

impl fmt::Display for SegmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The position of a data element in a segment ("Bezugsdatenelement"): the
/// one-based element number and, inside a data element group, the one-based
/// group element number (Formals B.7.3, H.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ElementRef {
    /// One-based position of the data element or group in the segment.
    pub element: u16,
    /// One-based position inside the group, if the element is a group.
    pub group_element: Option<u16>,
}

/// A protocol version of the family. A bank lists the ones it speaks in its
/// parameter data (`HIBPA`, Formals D.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Protocol {
    /// HBCI 2.2. An extension point: not implemented.
    Hbci220,
    /// FinTS 3.0.
    FinTs300,
    /// FinTS 4.1 (XML syntax). An extension point: not implemented.
    FinTs410,
}

impl Protocol {
    /// The value of the "HBCI-Version" element: 220, 300 or 410.
    pub fn hbci_version(self) -> u16 {
        match self {
            Self::Hbci220 => 220,
            Self::FinTs300 => 300,
            Self::FinTs410 => 410,
        }
    }
}

/// The dialog language a customer product may ask for ("Dialogsprache",
/// Formals C.3.1.3). It also selects the character subset of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Language {
    /// The bank's default language (code 0). Required while no bank
    /// parameter data is known.
    #[default]
    BankDefault,
    /// German (code 1).
    German,
    /// English (code 2).
    English,
    /// French (code 3).
    French,
}

impl Language {
    /// The code sent in the dialog initialisation.
    pub fn code(self) -> u8 {
        match self {
            Self::BankDefault => 0,
            Self::German => 1,
            Self::English => 2,
            Self::French => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tan_method_ids_cover_the_specified_ranges() {
        assert!(TanMethodId::new(900).unwrap().is_two_step());
        assert!(TanMethodId::new(997).is_ok());
        assert!(!TanMethodId::new(999).unwrap().is_two_step());
        for invalid in [0, 899, 998, 1000] {
            assert!(TanMethodId::new(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn segment_ids_are_inline_upper_case_identifiers() {
        const HKSAL: SegmentId = SegmentId::from_static("HKSAL");
        assert_eq!(HKSAL.as_str(), "HKSAL");
        assert_eq!(SegmentId::new("HITANS").unwrap().to_string(), "HITANS");
        for invalid in ["", "HK", "HKSALXX", "hksal", "HK+AL"] {
            assert!(SegmentId::new(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn protocol_and_language_codes_match_the_specification() {
        assert_eq!(Protocol::FinTs300.hbci_version(), 300);
        assert_eq!(Protocol::Hbci220.hbci_version(), 220);
        assert_eq!(Language::default().code(), 0);
        assert_eq!(Language::French.code(), 3);
    }
}
