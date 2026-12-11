//! International Bank Account Numbers (ISO 13616).

use std::fmt;
use std::str::FromStr;

use crate::{InvalidReason, InvalidValue};

const KIND: &str = "IBAN";

/// The longest IBAN, in characters (ISO 13616-1).
const MAX_LENGTH: usize = 34;
/// The shortest IBAN of the registry (Norway).
const MIN_LENGTH: usize = 15;

/// An International Bank Account Number (ISO 13616), held in the
/// electronic form: upper case, no blanks.
///
/// Personal data: `Debug` shows the country only (`Iban(DE…)`), and there
/// is no `Display`; [`Iban::as_str`] and [`Iban::to_print_form`] are the
/// explicit ways to the number.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Iban(String);

impl Iban {
    /// Validates an IBAN given in the electronic form
    /// (`DE89370400440532013000`) or the print form (groups of four
    /// separated by single blanks, `DE89 3704 0044 0532 0130 00`), letters
    /// in either case. Nothing else is accepted: no other separators, no
    /// leading or trailing blanks.
    ///
    /// Checked are: two letters for the country; check digits `02` to `98`
    /// (ISO 7064 mod 97-10 never produces others); the length of the
    /// country in the IBAN registry (another country is accepted with any
    /// length from 15 to 34, so that a country added to the registry later
    /// is not refused); and the check digits themselves.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, InvalidValue> {
        let error = |reason| InvalidValue::new(KIND, reason);
        let iban = electronic_form(text)?;
        let bytes = iban.as_bytes();
        if !(MIN_LENGTH..=MAX_LENGTH).contains(&bytes.len()) {
            return Err(error(InvalidReason::WrongLength));
        }
        let (country, check) = (iban.get(..2).unwrap_or_default(), iban.get(2..4).unwrap_or_default());
        if !country.bytes().all(|byte| byte.is_ascii_uppercase()) || !check.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(error(InvalidReason::InvalidCharacter));
        }
        if registered_length(country).is_some_and(|length| length != bytes.len()) {
            return Err(error(InvalidReason::WrongLength));
        }
        if !("02"..="98").contains(&check) || !mod97_holds(bytes) {
            return Err(error(InvalidReason::Checksum));
        }
        Ok(Self(iban))
    }

    /// The IBAN in the electronic form: upper case, no blanks.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The two letters of the country.
    pub fn country(&self) -> &str {
        self.0.get(..2).unwrap_or_default()
    }

    /// How many characters the IBANs of `country` (its two upper-case
    /// letters) have, for the countries of the IBAN registry; `None` for
    /// others. For a reader that has to find the end of an IBAN in a text.
    ///
    /// ```
    /// use kontofux_fints_types::Iban;
    ///
    /// assert_eq!(Iban::registered_length("DE"), Some(22));
    /// assert_eq!(Iban::registered_length("ZZ"), None);
    /// ```
    pub fn registered_length(country: &str) -> Option<usize> {
        registered_length(country)
    }

    /// The IBAN in the print form, in groups of four separated by blanks:
    /// `DE89 3704 0044 0532 0130 00`.
    pub fn to_print_form(&self) -> String {
        let mut print = String::with_capacity(self.0.len().saturating_add(self.0.len() / 4));
        for (index, character) in self.0.chars().enumerate() {
            if index > 0 && index % 4 == 0 {
                print.push(' ');
            }
            print.push(character);
        }
        print
    }
}

impl fmt::Debug for Iban {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Iban({}…)", self.country())
    }
}

impl FromStr for Iban {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

/// The electronic form of `text`: the print form's blanks removed (only
/// where the print form has them), letters upper-cased.
fn electronic_form(text: &str) -> Result<String, InvalidValue> {
    let error = |reason| InvalidValue::new(KIND, reason);
    // The print form of the longest IBAN has eight blanks.
    if text.len() > MAX_LENGTH + MAX_LENGTH / 4 {
        return Err(error(InvalidReason::WrongLength));
    }
    let groups: Vec<&str> = text.split(' ').collect();
    let last = groups.len().saturating_sub(1);
    for (index, group) in groups.iter().enumerate() {
        let fits = last == 0 || if index < last { group.len() == 4 } else { (1..=4).contains(&group.len()) };
        if !fits {
            return Err(error(InvalidReason::Malformed));
        }
        if !group.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(error(InvalidReason::InvalidCharacter));
        }
    }
    Ok(groups.concat().to_ascii_uppercase())
}

/// Whether the check digits hold (ISO 7064 mod 97-10): the first four
/// characters move to the end, letters count as 10 to 35, and the number
/// leaves the remainder 1 when divided by 97. `bytes` are upper-case ASCII
/// letters and digits.
#[allow(clippy::arithmetic_side_effects, reason = "the remainder stays below 97, every term below 10 000")]
fn mod97_holds(bytes: &[u8]) -> bool {
    let mut remainder: u32 = 0;
    for byte in bytes.iter().skip(4).chain(bytes.iter().take(4)) {
        remainder = match byte {
            b'0'..=b'9' => (remainder * 10 + u32::from(byte - b'0')) % 97,
            b'A'..=b'Z' => (remainder * 100 + u32::from(byte - b'A') + 10) % 97,
            _ => return false,
        };
    }
    remainder == 1
}

/// The length of the IBANs of `country`, for the countries of the IBAN
/// registry (SWIFT as ISO 13616 registration authority), all SEPA countries
/// among them.
fn registered_length(country: &str) -> Option<usize> {
    #[rustfmt::skip]
    const LENGTHS: [(&str, u8); 89] = [
        ("AD", 24), ("AE", 23), ("AL", 28), ("AT", 20), ("AZ", 28), ("BA", 20), ("BE", 16), ("BG", 22),
        ("BH", 22), ("BI", 27), ("BR", 29), ("BY", 28), ("CH", 21), ("CR", 22), ("CY", 28), ("CZ", 24),
        ("DE", 22), ("DJ", 27), ("DK", 18), ("DO", 28), ("EE", 20), ("EG", 29), ("ES", 24), ("FI", 18),
        ("FK", 18), ("FO", 18), ("FR", 27), ("GB", 22), ("GE", 22), ("GI", 23), ("GL", 18), ("GR", 27),
        ("GT", 28), ("HN", 28), ("HR", 21), ("HU", 28), ("IE", 22), ("IL", 23), ("IQ", 23), ("IS", 26),
        ("IT", 27), ("JO", 30), ("KW", 30), ("KZ", 20), ("LB", 28), ("LC", 32), ("LI", 21), ("LT", 20),
        ("LU", 20), ("LV", 21), ("LY", 25), ("MC", 27), ("MD", 24), ("ME", 22), ("MK", 19), ("MN", 20),
        ("MR", 27), ("MT", 31), ("MU", 30), ("NI", 28), ("NL", 18), ("NO", 15), ("OM", 23), ("PK", 24),
        ("PL", 28), ("PS", 29), ("PT", 25), ("QA", 29), ("RO", 24), ("RS", 22), ("RU", 33), ("SA", 24),
        ("SC", 31), ("SD", 18), ("SE", 24), ("SI", 19), ("SK", 24), ("SM", 27), ("SO", 23), ("ST", 25),
        ("SV", 28), ("TL", 23), ("TN", 24), ("TR", 26), ("UA", 29), ("VA", 22), ("VG", 24), ("XK", 20),
        ("YE", 30),
    ];
    LENGTHS.iter().find(|(code, _)| *code == country).map(|(_, length)| usize::from(*length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(text: &str) -> InvalidReason {
        Iban::parse(text).unwrap_err().reason()
    }

    #[test]
    fn the_electronic_and_the_print_form_are_read() {
        // The example IBANs of the standard and of the Bundesbank.
        for text in ["DE89370400440532013000", "de89 3704 0044 0532 0130 00", "De89 3704 0044 0532 0130 00"] {
            assert_eq!(Iban::parse(text).unwrap().as_str(), "DE89370400440532013000", "{text}");
        }
        let iban = Iban::parse("GB82WEST12345698765432").unwrap();
        assert_eq!((iban.country(), format!("{iban:?}")), ("GB", "Iban(GB…)".to_owned()));
        assert_eq!(iban.to_print_form(), "GB82 WEST 1234 5698 7654 32");
        assert!(Iban::parse("NO9386011117947").is_ok(), "the shortest of the registry");
    }

    #[test]
    fn other_layouts_are_refused() {
        for malformed in ["DE89  3704 0044 0532 0130 00", "DE8 93704 0044 0532 0130 00", " DE89370400440532013000"] {
            assert_eq!(reason(malformed), InvalidReason::Malformed, "{malformed}");
        }
        assert_eq!(reason("DE89370400440532013000 "), InvalidReason::Malformed);
        for character in ["DE89-3704-0044-0532-0130-00", "DE8937040044053201300Ä", "DE89\t370400440532013000"] {
            assert_eq!(reason(character), InvalidReason::InvalidCharacter, "{character}");
        }
        assert_eq!(reason("1289370400440532013000"), InvalidReason::InvalidCharacter);
        assert_eq!(reason(""), InvalidReason::WrongLength);
        assert_eq!(reason(&"DE".repeat(30)), InvalidReason::WrongLength);
    }

    #[test]
    fn lengths_of_the_registry_and_check_digits_are_enforced() {
        assert_eq!(reason("DE8937040044053201300"), InvalidReason::WrongLength, "German IBANs have 22");
        assert_eq!(reason("GB82WEST1234569876543"), InvalidReason::WrongLength);
        assert_eq!(reason("DE89370400440532013001"), InvalidReason::Checksum);
        assert_eq!(registered_length("FR"), Some(27));
        assert_eq!(registered_length("ZZ"), None);
        // 00, 01 and 99 never result from mod 97-10, but a
        // number whose check digits are 97 also passes the remainder test
        // with 00, and one with 98 with 01.
        let mut aliases = 0;
        for account in 0..2_000u32 {
            let bban = format!("37040044{account:010}");
            let real = (2..=98).map(|check| format!("DE{check:02}{bban}")).find(|iban| mod97_holds(iban.as_bytes()));
            let Some(real) = real else { continue };
            let alias = match &real[2..4] {
                "97" => format!("DE00{bban}"),
                "98" => format!("DE01{bban}"),
                _ => continue,
            };
            assert!(mod97_holds(alias.as_bytes()) && Iban::parse(&real).is_ok());
            assert_eq!(reason(&alias), InvalidReason::Checksum, "{alias}");
            aliases += 1;
        }
        assert!(aliases > 0, "no example found");
        assert_eq!(reason("DE99370400440532013000"), InvalidReason::Checksum);
    }
}
