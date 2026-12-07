//! ISO 20022 message schemas: how a camt or pain document names its format.
//!
//! A schema is identified by a name such as `pain.001.001.09`: the business
//! area and message (`pain.001`, a customer credit transfer initiation), a
//! variant (`001` is the ISO original; the German banking industry
//! published restricted variants `002` and `003`) and a version (`09`). In
//! a document it appears as the XML namespace
//! `urn:iso:std:iso:20022:tech:xsd:pain.001.001.09`; banks list the schemas
//! they accept in the same form (in FinTS: the "SEPA descriptors").

use std::fmt;

/// The ISO 20022 messages this crate deals with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Message {
    /// `camt.052`: account report (intraday and booked transactions).
    Camt052,
    /// `camt.053`: account statement.
    Camt053,
    /// `camt.054`: debit and credit notification.
    Camt054,
    /// `pain.001`: customer credit transfer initiation.
    Pain001,
    /// `pain.002`: payment status report.
    Pain002,
    /// `pain.008`: customer direct debit initiation.
    Pain008,
}

impl Message {
    const NAMES: [(Self, &'static str); 6] = [
        (Self::Camt052, "camt.052"),
        (Self::Camt053, "camt.053"),
        (Self::Camt054, "camt.054"),
        (Self::Pain001, "pain.001"),
        (Self::Pain002, "pain.002"),
        (Self::Pain008, "pain.008"),
    ];

    /// The name of the message, for example `pain.001`.
    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(message, _)| *message == self).map_or("", |(_, name)| name)
    }
}

/// One schema: message, variant and version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Schema {
    message: Message,
    variant: u16,
    version: u8,
}

/// The namespace prefix of an ISO 20022 schema.
pub(crate) const ISO_20022_NAMESPACE: &str = "urn:iso:std:iso:20022:tech:xsd:";

impl Schema {
    /// A schema by its parts: `Schema::new(Message::Pain001, 1, 9)` is
    /// `pain.001.001.09`. `None` if variant or version are out of range
    /// (three and two digits).
    pub const fn new(message: Message, variant: u16, version: u8) -> Option<Self> {
        if variant > 999 || version > 99 { None } else { Some(Self { message, variant, version }) }
    }

    /// A schema from literals of this crate, which are in range (the tests
    /// read every such schema back from its name).
    pub(crate) const fn known(message: Message, variant: u16, version: u8) -> Self {
        Self { message, variant, version }
    }

    /// Reads a schema name, with or without a namespace prefix:
    /// `pain.001.001.09`, `urn:iso:std:iso:20022:tech:xsd:pain.001.001.09`,
    /// and the older forms banks still list, such as
    /// `urn:swift:xsd:$pain.001.002.02` and `sepade.pain.001.001.02.xsd`.
    /// `None` for anything else, including a message this crate does not
    /// deal with.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        let name = name.rsplit(':').next().unwrap_or(name);
        let name = name.strip_prefix('$').unwrap_or(name);
        let name = name.strip_suffix(".xsd").unwrap_or(name);
        let name = name.strip_prefix("sepade.").unwrap_or(name);
        let (message, rest) = Message::NAMES
            .iter()
            .find_map(|(message, prefix)| Some((*message, name.strip_prefix(prefix)?.strip_prefix('.')?)))?;
        let (variant, version) = rest.split_once('.')?;
        let digits = |part: &str, len: usize| part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit());
        if !digits(variant, 3) || !digits(version, 2) {
            return None;
        }
        Self::new(message, variant.parse().ok()?, version.parse().ok()?)
    }

    /// The message.
    pub fn message(self) -> Message {
        self.message
    }

    /// The variant: 1 for the ISO original.
    pub fn variant(self) -> u16 {
        self.variant
    }

    /// The version.
    pub fn version(self) -> u8 {
        self.version
    }

    /// The namespace of a document in this schema:
    /// `urn:iso:std:iso:20022:tech:xsd:pain.001.001.09`.
    pub fn namespace(self) -> String {
        format!("{ISO_20022_NAMESPACE}{self}")
    }
}

impl fmt::Display for Schema {
    /// The short name: `pain.001.001.09`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:03}.{:02}", self.message.name(), self.variant, self.version)
    }
}

/// Picks, from the schemas a bank offers, the one a writer should use.
///
/// `supported` lists what the writer can produce, best first. The result is
/// the best supported schema that the bank offers, together with the
/// position of the bank's own spelling of it in `offered`. A document must
/// be submitted under exactly that spelling, which is why the index and
/// not a normalised name is returned.
pub fn choose<S: AsRef<str>>(supported: &[Schema], offered: &[S]) -> Option<(Schema, usize)> {
    supported.iter().find_map(|schema| {
        let position = offered.iter().position(|name| Schema::parse(name.as_ref()) == Some(*schema))?;
        Some((*schema, position))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_names_are_read_in_every_spelling_banks_use() {
        let pain = Schema::new(Message::Pain001, 1, 9).unwrap();
        for name in [
            "pain.001.001.09",
            "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09",
            " urn:iso:std:iso:20022:tech:xsd:pain.001.001.09 ",
            "pain.001.001.09.xsd",
        ] {
            assert_eq!(Schema::parse(name), Some(pain), "{name}");
        }
        assert_eq!(Schema::parse("urn:swift:xsd:$pain.001.002.02"), Schema::new(Message::Pain001, 2, 2));
        assert_eq!(Schema::parse("sepade.pain.001.001.02.xsd"), Schema::new(Message::Pain001, 1, 2));
        assert_eq!(
            Schema::parse("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"),
            Schema::new(Message::Camt052, 1, 8)
        );
        for invalid in
            ["", "pain.001", "pain.001.001", "pain.001.1.9", "pain.001.001.9a", "pacs.008.001.08", "pain.0010.001.09"]
        {
            assert_eq!(Schema::parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn a_schema_prints_its_name_and_namespace() {
        let schema = Schema::parse("pain.008.003.02").unwrap();
        assert_eq!((schema.message(), schema.variant(), schema.version()), (Message::Pain008, 3, 2));
        assert_eq!(schema.to_string(), "pain.008.003.02");
        assert_eq!(schema.namespace(), "urn:iso:std:iso:20022:tech:xsd:pain.008.003.02");
        assert_eq!(Schema::parse(&schema.namespace()), Some(schema));
        assert!(Schema::new(Message::Pain001, 1000, 1).is_none() && Schema::new(Message::Pain001, 1, 100).is_none());
    }

    #[test]
    fn the_best_supported_schema_the_bank_offers_is_chosen() {
        let schema = |name: &str| Schema::parse(name).unwrap();
        let supported = [schema("pain.001.001.09"), schema("pain.001.001.03"), schema("pain.001.003.03")];
        let offered = [
            "urn:iso:std:iso:20022:tech:xsd:pain.008.001.02",
            "urn:iso:std:iso:20022:tech:xsd:pain.001.003.03",
            "urn:iso:std:iso:20022:tech:xsd:pain.001.001.03",
            "something else",
        ];
        assert_eq!(choose(&supported, &offered), Some((schema("pain.001.001.03"), 2)));
        assert_eq!(choose(&supported, &offered[..2]), Some((schema("pain.001.003.03"), 1)));
        assert_eq!(choose(&supported, &offered[..1]), None);
        assert_eq!(choose::<&str>(&supported, &[]), None);
    }
}
