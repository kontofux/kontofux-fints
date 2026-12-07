//! What the writers of customer initiations share (feature `xml`): pain.001
//! and pain.008, both "customer initiation" messages of ISO 20022 with the
//! same building blocks ([DK 2.2.1], [DK 2.2.2]).
//!
//! - the values: [`Account`], [`Remittance`], [`Created`], the finished
//!   [`Document`] with its [`DocumentKind`], and the [`WriteOptions`]
//!   (re-exported by each writer's module);
//! - the canonical XML form ([`xml::Writer`]) and the rules every value
//!   follows ([`rules`]), with the character set policy the caller chose;
//! - the elements both messages have in the same form: the group header,
//!   parties, accounts, agents and the remittance information, in the
//!   spelling of the schema version ([`Spelling`]).
//!
//! A writer for a further message adds a module of its own with its
//! payment information and transaction elements and uses these.

mod model;
pub(crate) mod rules;
pub(crate) mod xml;

pub(crate) use self::model::Redacted;
pub use self::model::{Account, Created, Document, DocumentKind, LocalInstrument, NOT_PROVIDED, Remittance};

use self::xml::Writer;
use crate::charset::CharacterSet;
use crate::diag::WriteError;
use crate::iso20022::Schema;
use crate::types::{Bic, Iban};

/// How a document is written, beyond what it says: the character set its
/// names and texts may use, and whether the root names the location of its
/// schema. `Default` is the German banks' set ([`CharacterSet::Dk`]) and no
/// schema location; a [`CharacterSet`] converts into the options with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct WriteOptions {
    /// The characters names and texts may have; others are refused.
    pub characters: CharacterSet,
    /// Whether the root element carries `xsi:schemaLocation`, as every
    /// example of the DFÜ agreement has it. The standard does not require
    /// it; a bank front end that does is served with this.
    pub schema_location: bool,
}

impl WriteOptions {
    /// The options with `characters`.
    pub fn with_characters(mut self, characters: CharacterSet) -> Self {
        self.characters = characters;
        self
    }

    /// The options with the schema location on the root element.
    pub fn with_schema_location(mut self) -> Self {
        self.schema_location = true;
        self
    }
}

impl From<CharacterSet> for WriteOptions {
    fn from(characters: CharacterSet) -> Self {
        Self { characters, schema_location: false }
    }
}

/// How a schema version spells what the writers share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spelling {
    /// The element of a BIC: `BIC` up to version 3 of a message (the 2009
    /// versions, pain.001.001.03, pain.008.001.02), `BICFI` after.
    pub bic: &'static str,
}

impl Spelling {
    pub(crate) fn of(schema: Schema) -> Self {
        Self { bic: if schema.version() <= 3 { "BIC" } else { "BICFI" } }
    }
}

/// The group header ([DK 2.2.1.3], [DK 2.2.2.3]): message identification,
/// creation time, number and sum of the transactions, and the initiating
/// party by name.
pub(crate) struct GroupHeader<'a> {
    pub message_id: &'a str,
    pub created: Created,
    pub count: usize,
    pub total_cents: i64,
    pub initiating_party: &'a str,
}

impl GroupHeader<'_> {
    pub(crate) fn write(&self, writer: &mut Writer, characters: CharacterSet) -> Result<(), WriteError> {
        rules::identification("MsgId", self.message_id)?;
        let created = rules::created(self.created)?;
        writer.element("GrpHdr", |writer| {
            writer.leaf("MsgId", self.message_id);
            writer.leaf("CreDtTm", &created);
            writer.leaf("NbOfTxs", &self.count.to_string());
            writer.leaf("CtrlSum", &xml::format_cents(self.total_cents));
            party(writer, "InitgPty", self.initiating_party, characters)
        })
    }
}

/// A party by name: `<Dbtr><Nm>…</Nm></Dbtr>`.
pub(crate) fn party(
    writer: &mut Writer,
    element: &'static str,
    name: &str,
    characters: CharacterSet,
) -> Result<(), WriteError> {
    rules::text("Nm", name, rules::NAME, characters)?;
    writer.element(element, |writer| {
        writer.leaf("Nm", name);
        Ok(())
    })
}

/// An account by its IBAN: `<DbtrAcct><Id><IBAN>…</IBAN></Id></DbtrAcct>`.
pub(crate) fn account(writer: &mut Writer, element: &'static str, iban: &Iban) -> Result<(), WriteError> {
    writer.element(element, |writer| {
        writer.element("Id", |writer| {
            writer.leaf("IBAN", iban.as_str());
            Ok(())
        })
    })
}

/// The agent (bank) of an account: by its BIC, or, where the agent is
/// mandatory and the BIC unknown, the constant `NOTPROVIDED` ([DK
/// 2.2.1.5]); an optional agent without a BIC is left out.
pub(crate) fn agent(
    writer: &mut Writer,
    element: &'static str,
    bic: Option<&Bic>,
    mandatory: bool,
    spelling: Spelling,
) -> Result<(), WriteError> {
    if bic.is_none() && !mandatory {
        return Ok(());
    }
    writer.element(element, |writer| {
        writer.element("FinInstnId", |writer| {
            match bic {
                Some(bic) => writer.leaf(spelling.bic, bic.as_str()),
                None => writer.element("Othr", |writer| {
                    writer.leaf("Id", NOT_PROVIDED);
                    Ok(())
                })?,
            }
            Ok(())
        })
    })
}

/// The remittance information ([DK 2.2.1.7]): unstructured text, or a
/// structured creditor reference of the type `SCOR`; nothing for none.
pub(crate) fn remittance(
    writer: &mut Writer,
    remittance: &Remittance,
    characters: CharacterSet,
) -> Result<(), WriteError> {
    match remittance {
        Remittance::Unstructured(text) => {
            rules::text("Ustrd", text, rules::REMITTANCE, characters)?;
            writer.element("RmtInf", |writer| {
                writer.leaf("Ustrd", text);
                Ok(())
            })
        }
        Remittance::CreditorReference(reference) => {
            rules::creditor_reference(reference)?;
            writer.element("RmtInf", |writer| {
                writer.element("Strd", |writer| {
                    writer.element("CdtrRefInf", |writer| {
                        writer.element("Tp", |writer| {
                            writer.element("CdOrPrtry", |writer| {
                                writer.leaf("Cd", "SCOR");
                                Ok(())
                            })
                        })?;
                        writer.leaf("Ref", reference);
                        Ok(())
                    })
                })
            })
        }
        Remittance::None => Ok(()),
    }
}

/// A code element: `<Purp><Cd>SALA</Cd></Purp>`, the code checked and
/// refused naming `field`.
pub(crate) fn code(
    writer: &mut Writer,
    element: &'static str,
    field: &'static str,
    value: &str,
) -> Result<(), WriteError> {
    rules::code(field, value)?;
    writer.element(element, |writer| {
        writer.leaf("Cd", value);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iso20022::Message;

    #[test]
    fn the_bic_element_follows_the_schema_version() {
        let spelling = |message, variant, version| Spelling::of(Schema::new(message, variant, version).unwrap()).bic;
        assert_eq!(spelling(Message::Pain001, 1, 3), "BIC");
        assert_eq!(spelling(Message::Pain001, 3, 3), "BIC");
        assert_eq!(spelling(Message::Pain001, 1, 9), "BICFI");
        assert_eq!(spelling(Message::Pain008, 1, 2), "BIC");
        assert_eq!(spelling(Message::Pain008, 1, 8), "BICFI");
    }

    #[test]
    fn a_mandatory_agent_without_bic_is_not_provided_and_an_optional_one_absent() {
        let spelling = Spelling { bic: "BICFI" };
        let mut writer = Writer::new("urn:x");
        agent(&mut writer, "DbtrAgt", None, true, spelling).unwrap();
        agent(&mut writer, "CdtrAgt", None, false, spelling).unwrap();
        let text = String::from_utf8(writer.finish()).unwrap();
        assert!(text.contains("<DbtrAgt>\n    <FinInstnId>\n      <Othr>\n        <Id>NOTPROVIDED</Id>"), "{text}");
        assert!(!text.contains("CdtrAgt"), "{text}");
    }
}
