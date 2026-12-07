//! Banks: national bank codes and Business Identifier Codes.

use std::fmt;
use std::str::FromStr;

use crate::{InvalidReason, InvalidValue};

/// Identifies a bank nationally: ISO 3166-1 numeric country code plus the
/// national bank code, as FinTS addresses a bank ("Kreditinstitutskennung").
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BankCode {
    country: u16,
    code: String,
}

impl BankCode {
    /// The ISO 3166-1 numeric code of Germany.
    pub const GERMANY: u16 = 280;

    /// The longest national bank code, in characters.
    pub const MAX_CODE_LENGTH: usize = 30;

    /// A German bank, identified by its Bankleitzahl: exactly eight digits.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn germany(bankleitzahl: &str) -> Result<Self, InvalidValue> {
        const KIND: &str = "Bankleitzahl";
        if bankleitzahl.len() != 8 {
            return Err(InvalidValue::new(KIND, InvalidReason::WrongLength));
        }
        if !bankleitzahl.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(InvalidValue::new(KIND, InvalidReason::InvalidCharacter));
        }
        Ok(Self { country: Self::GERMANY, code: bankleitzahl.to_owned() })
    }

    /// A bank in any country: a numeric country code of at most three
    /// digits and a national code of 1 to [`Self::MAX_CODE_LENGTH`]
    /// printable ASCII characters without leading or trailing blanks. A
    /// German code is checked as by [`Self::germany`].
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn new(country: u16, code: &str) -> Result<Self, InvalidValue> {
        const KIND: &str = "bank code";
        if country > 999 {
            return Err(InvalidValue::new("country code", InvalidReason::OutOfRange));
        }
        if country == Self::GERMANY {
            return Self::germany(code);
        }
        if code.is_empty() {
            return Err(InvalidValue::new(KIND, InvalidReason::Empty));
        }
        if code.len() > Self::MAX_CODE_LENGTH {
            return Err(InvalidValue::new(KIND, InvalidReason::TooLong { max: Self::MAX_CODE_LENGTH }));
        }
        let printable = code.bytes().all(|byte| byte.is_ascii_graphic() || byte == b' ');
        if !printable || code.starts_with(' ') || code.ends_with(' ') {
            return Err(InvalidValue::new(KIND, InvalidReason::InvalidCharacter));
        }
        Ok(Self { country, code: code.to_owned() })
    }

    /// The ISO 3166-1 numeric country code.
    pub fn country(&self) -> u16 {
        self.country
    }

    /// The national bank code, for example the eight digits of a
    /// Bankleitzahl.
    pub fn code(&self) -> &str {
        &self.code
    }
}

impl fmt::Display for BankCode {
    /// Country and code: `280:10010010`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.country, self.code)
    }
}

/// A Business Identifier Code (ISO 9362), in upper case.
///
/// Equality is exact: an eight-character BIC and the same BIC with the
/// branch code `XXX` are different values that name the same office;
/// [`Bic::office`] is the same for both.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Bic(String);

impl Bic {
    /// Validates a BIC: four letters for the institution, two letters for
    /// the country, two letters or digits for the location, and optionally
    /// three letters or digits for the branch. Lower case is accepted and
    /// converted; nothing else (no blanks).
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        const KIND: &str = "BIC";
        if text.len() != 8 && text.len() != 11 {
            return Err(InvalidValue::new(KIND, InvalidReason::WrongLength));
        }
        let valid = text
            .bytes()
            .enumerate()
            .all(|(index, byte)| if index < 6 { byte.is_ascii_alphabetic() } else { byte.is_ascii_alphanumeric() });
        if !valid {
            return Err(InvalidValue::new(KIND, InvalidReason::InvalidCharacter));
        }
        Ok(Self(text.to_ascii_uppercase()))
    }

    /// The BIC as given, in upper case.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The two letters of the country.
    pub fn country(&self) -> &str {
        self.0.get(4..6).unwrap_or_default()
    }

    /// The first eight characters: institution, country and location.
    pub fn institution(&self) -> &str {
        self.0.get(..8).unwrap_or(&self.0)
    }

    /// The BIC without a branch code that only names the primary office:
    /// `ABCDDEFFXXX` and `ABCDDEFF` both give `ABCDDEFF`; `ABCDDEFF123`
    /// stays as it is.
    pub fn office(&self) -> &str {
        self.0.strip_suffix("XXX").filter(|rest| rest.len() == 8).unwrap_or(&self.0)
    }
}

impl fmt::Display for Bic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Bic {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_codes_are_validated() {
        let bank = BankCode::germany("10010010").unwrap();
        assert_eq!((bank.country(), bank.code(), bank.to_string()), (280, "10010010", "280:10010010".to_owned()));
        assert_eq!(BankCode::new(280, "10010010"), Ok(bank));
        assert_eq!(BankCode::germany("1001001").unwrap_err().reason(), InvalidReason::WrongLength);
        assert_eq!(BankCode::germany("1001001x").unwrap_err().reason(), InvalidReason::InvalidCharacter);
        assert_eq!(BankCode::new(280, "100 100 10").unwrap_err().reason(), InvalidReason::WrongLength);
        assert_eq!(BankCode::new(1000, "1").unwrap_err().reason(), InvalidReason::OutOfRange);
        assert_eq!(BankCode::new(40, "12000").unwrap().code(), "12000");
        assert_eq!(BankCode::new(40, "").unwrap_err().reason(), InvalidReason::Empty);
        assert_eq!(BankCode::new(40, " 1").unwrap_err().reason(), InvalidReason::InvalidCharacter);
        assert_eq!(BankCode::new(40, "1\u{7f}").unwrap_err().reason(), InvalidReason::InvalidCharacter);
        assert_eq!(BankCode::new(40, &"1".repeat(31)).unwrap_err().reason(), InvalidReason::TooLong { max: 30 });
    }

    #[test]
    fn bics_have_eight_or_eleven_characters() {
        let bic = Bic::parse("cobadeffxxx").unwrap();
        assert_eq!((bic.as_str(), bic.country(), bic.institution()), ("COBADEFFXXX", "DE", "COBADEFF"));
        assert_eq!((bic.office(), "COBADEFF".parse::<Bic>().unwrap().office()), ("COBADEFF", "COBADEFF"));
        assert_eq!(Bic::parse("COBADEFF123").unwrap().office(), "COBADEFF123");
        for length in ["", "COBADEF", "COBADEFFX", " COBADEFF"] {
            assert_eq!(Bic::parse(length).unwrap_err().reason(), InvalidReason::WrongLength, "{length}");
        }
        for character in ["C0BADEFF", "COBADEFFXX-", "COBADEF ", "COBADEÄ"] {
            assert_eq!(Bic::parse(character).unwrap_err().reason(), InvalidReason::InvalidCharacter, "{character}");
        }
    }
}
