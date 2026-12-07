//! The postal address of a debtor ([DK 2.2.2.10.1]): required for a
//! debtor outside the EU/EEA ([DK 2.2.2.6] `Dbtr/PstlAdr`; [Messages
//! C.10.2.5.4.1] "Gemäß GTVO …").

use std::fmt;

use crate::charset::CharacterSet;
use crate::diag::WriteError;
use crate::pain::rules;
use crate::pain::xml::Writer;
use crate::types::Iban;

/// `StrtNm`, `Max70Text` ([DK 2.2.2.10.1]).
const STREET: usize = 70;
/// `TwnNm`, `Max35Text`.
const TOWN: usize = 35;
/// `BldgNb` and `PstCd`, `Max16Text`.
const SHORT: usize = 16;
/// `AdrLine` of the 2009 schema, `Max70Text` ([XSD
/// pain.008.001.02_GBIC_3] `PostalAddressSEPA`).
const LINE: usize = 70;

/// The countries of the EU and the EEA (ISO 3166 codes, as the first two
/// characters of their IBANs): a debtor whose bank is elsewhere needs a
/// postal address ([DK 2.2.2.6] `Dbtr/PstlAdr`: "if the payer's payment
/// service provider is not located in an EU/EEA country"). The EU's
/// outermost regions use the IBANs of their states.
const EEA: [&str; 30] = [
    "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GR", "HR", "HU", "IE", "IT", "LT", "LU", "LV",
    "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK", "IS", "LI", "NO",
];

/// Whether a debtor with the account `iban` must have a postal address:
/// its bank is outside the EU/EEA.
pub(super) fn required_for(iban: &Iban) -> bool {
    !EEA.contains(&iban.country())
}

/// A postal address.
///
/// pain.008.001.08 writes it structured, as the DK rule for ISO version
/// 2019 asks ("TownName … Is to be assigned", "Country … Is to be
/// assigned"; street, building number and post code where known);
/// pain.008.001.02 knows only the country and two free address lines,
/// which the writer fills with street and building number, and post code
/// and town.
#[derive(Clone, PartialEq, Eq)]
pub struct PostalAddress {
    country: String,
    town: String,
    post_code: Option<String>,
    street: Option<String>,
    building_number: Option<String>,
}

impl PostalAddress {
    /// An address in `town` in `country` (ISO 3166 code of two upper-case
    /// letters, checked when the document is written). The town has at
    /// most 35 characters.
    pub fn new(country: impl Into<String>, town: impl Into<String>) -> Self {
        Self { country: country.into(), town: town.into(), post_code: None, street: None, building_number: None }
    }

    /// The post code, at most 16 characters.
    #[must_use]
    pub fn with_post_code(mut self, post_code: impl Into<String>) -> Self {
        self.post_code = Some(post_code.into());
        self
    }

    /// The street (at most 70 characters) and, if there is one, the building
    /// number (at most 16).
    #[must_use]
    pub fn with_street(mut self, street: impl Into<String>, building_number: Option<String>) -> Self {
        self.street = Some(street.into());
        self.building_number = building_number;
        self
    }

    /// The country code.
    pub fn country(&self) -> &str {
        &self.country
    }

    /// The town.
    pub fn town(&self) -> &str {
        &self.town
    }

    /// The post code, if given.
    pub fn post_code(&self) -> Option<&str> {
        self.post_code.as_deref()
    }

    /// The street, if given.
    pub fn street(&self) -> Option<&str> {
        self.street.as_deref()
    }

    /// The building number, if given.
    pub fn building_number(&self) -> Option<&str> {
        self.building_number.as_deref()
    }
}

/// An address is personal data: only the country is printed.
impl fmt::Debug for PostalAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PostalAddress").field("country", &self.country).finish_non_exhaustive()
    }
}

impl PostalAddress {
    /// Checks every field ([DK 2.2.2.10.1]): lengths, the texts in
    /// `characters`, the country a code of two upper-case letters.
    fn check(&self, characters: CharacterSet) -> Result<(), WriteError> {
        if let Some(street) = &self.street {
            rules::text("StrtNm", street, STREET, characters)?;
        }
        if let Some(number) = &self.building_number {
            rules::text("BldgNb", number, SHORT, characters)?;
        }
        if let Some(post_code) = &self.post_code {
            rules::text("PstCd", post_code, SHORT, characters)?;
        }
        rules::text("TwnNm", &self.town, TOWN, characters)?;
        let country = self.country.len() == 2 && self.country.bytes().all(|byte| byte.is_ascii_uppercase());
        if country { Ok(()) } else { Err(WriteError::Code { field: "Ctry" }) }
    }

    /// `PstlAdr` in the form of the schema: structured (`structured`,
    /// pain.008.001.08: street, building number, post code, town, country
    /// in the order of the schema), or the country and up to two lines
    /// (pain.008.001.02: street and number, post code and town).
    pub(super) fn write(
        &self,
        writer: &mut Writer,
        structured: bool,
        characters: CharacterSet,
    ) -> Result<(), WriteError> {
        self.check(characters)?;
        if !structured {
            return self.write_lines(writer);
        }
        writer.element("PstlAdr", |writer| {
            let optional = [("StrtNm", &self.street), ("BldgNb", &self.building_number), ("PstCd", &self.post_code)];
            for (element, value) in optional {
                if let Some(value) = value {
                    writer.leaf(element, value);
                }
            }
            writer.leaf("TwnNm", &self.town);
            writer.leaf("Ctry", &self.country);
            Ok(())
        })
    }

    /// The 2009 form: `Ctry` and the address lines, each at most 70
    /// characters.
    fn write_lines(&self, writer: &mut Writer) -> Result<(), WriteError> {
        let joined = |first: Option<&String>, second: Option<&String>| -> Option<String> {
            let parts: Vec<&str> = [first, second].into_iter().flatten().map(String::as_str).collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        };
        let street = self.street.as_ref().and_then(|_| joined(self.street.as_ref(), self.building_number.as_ref()));
        let town = joined(self.post_code.as_ref(), Some(&self.town));
        let lines: Vec<String> = [street, town].into_iter().flatten().collect();
        if lines.iter().any(|line| line.chars().count() > LINE) {
            return Err(WriteError::Length { field: "AdrLine", max: LINE });
        }
        writer.element("PstlAdr", |writer| {
            writer.leaf("Ctry", &self.country);
            for line in &lines {
                writer.leaf("AdrLine", line);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(address: &PostalAddress) -> String {
        let mut writer = Writer::new("urn:x");
        address.write(&mut writer, false, CharacterSet::Dk).unwrap();
        String::from_utf8(writer.finish()).unwrap()
    }

    #[test]
    fn the_older_schema_gets_only_the_lines_there_is_something_for() {
        // [XSD pain.008.001.02_GBIC_3] PostalAddressSEPA: Ctry, up to two
        // AdrLine.
        let town = lines(&PostalAddress::new("CH", "Zürich"));
        assert_eq!(town.matches("<AdrLine>").count(), 1, "{town}");
        assert!(town.contains("<AdrLine>Zürich</AdrLine>"), "{town}");
        let street = lines(&PostalAddress::new("CH", "Zürich").with_street("Bahnhofstrasse", None));
        assert!(street.contains("<AdrLine>Bahnhofstrasse</AdrLine>\n    <AdrLine>Zürich</AdrLine>"), "{street}");
    }

    #[test]
    fn the_eea_is_the_eu_and_iceland_liechtenstein_norway() {
        let mut codes = EEA.to_vec();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 30, "27 EU states and 3 EEA states, each once");
        let iban = |text: &str| Iban::parse(text).unwrap();
        assert!(!required_for(&iban("DE89370400440532013000")));
        assert!(!required_for(&iban("NO9386011117947")));
        assert!(required_for(&iban("CH9300762011623852957")));
        assert!(required_for(&iban("GB82WEST12345698765432")));
    }
}
