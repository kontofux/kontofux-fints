//! The pain.001 writer: ISO 20022 customer credit transfer initiation with
//! the rules of the German banking industry, DFÜ agreement, appendix 3,
//! version 26.11, chapter 2 (cited as `[DK 2.x]`), and what FinTS adds for
//! the documents it carries ([Messages C.10.2], [Messages C.10.3]).
//!
//! Expected documents: `tests/vectors/pain001/`, in the writer's canonical
//! form (`kontofux_fints_formats::pain001`, "Canonical form").

mod canonical;
mod charset;
mod negotiation;
mod reading;
mod roundtrip;
mod schema;
mod strict;
mod ultimate;

use kontofux_fints_formats::charset::{CharacterSet, InvalidCharacter};
use kontofux_fints_formats::iso20022::Schema;
use kontofux_fints_formats::pain001::{Account, Created, CreditTransfer, Document, Initiation, Remittance};
use kontofux_fints_formats::{Bic, Decimal, WriteError, pain001};

use crate::support::{date, iban};

/// A schema by its name.
pub fn schema(name: &str) -> Schema {
    Schema::parse(name).unwrap()
}

/// 18 November 2026, 12:00:05.
pub fn created() -> Created {
    Created { date: date(2026, 11, 18), hour: 12, minute: 0, second: 5 }
}

/// The debtor of every vector.
pub fn debtor() -> Account {
    Account::new("Max Mustermann", iban("DE89370400440532013000"))
}

/// 12.50 euro to Erika Mustermann for "Rechnung 42".
pub fn to_erika() -> CreditTransfer {
    CreditTransfer::new(
        Account::new("Erika Mustermann", iban("DE17123456780000000001")),
        Decimal::new(1_250, 2).unwrap(),
    )
    .with_remittance(Remittance::Unstructured("Rechnung 42".to_owned()))
}

/// A single transfer as soon as possible: `single_*.xml`.
pub fn single() -> Initiation {
    Initiation::new("MSG-2026-11-18-1", created(), debtor()).with_transfer(to_erika())
}

/// A scheduled transfer with BICs, end-to-end identification, purpose and
/// creditor reference: `scheduled_v09.xml`.
pub fn scheduled() -> Initiation {
    let shop = Account::new("Feinkost O'Neill GmbH", iban("DE76123456780000000006")).with_bic(bic("BANKDEFFXXX"));
    let transfer = CreditTransfer::new(shop, Decimal::new(15_534, 2).unwrap())
        .with_end_to_end_id("RE-2026-0042")
        .with_purpose_code("GDDS")
        .with_remittance(Remittance::CreditorReference("RF18539007547034".to_owned()));
    Initiation::new("MSG-2026-11-18-2", created(), debtor().with_bic(bic("COBADEFFXXX")))
        .with_execution_date(date(2026, 12, 1))
        .with_transfer(transfer)
}

/// Two salaries in one batch booking: `batch_v09.xml`.
pub fn batch() -> Initiation {
    let salary = |name: &str, account: &str, cents: i64, id: &str| {
        CreditTransfer::new(Account::new(name, iban(account)), Decimal::new(cents, 2).unwrap())
            .with_end_to_end_id(id)
            .with_purpose_code("SALA")
            .with_remittance(Remittance::Unstructured("Gehalt November".to_owned()))
    };
    Initiation::new("MSG-2026-11-18-3", created(), debtor())
        .with_batch_booking(true)
        .with_category_purpose("SALA")
        .with_transfer(salary("Erika Mustermann", "DE33123456780000000004", 12_000, "SAL-11-001"))
        .with_transfer(salary("Moritz Muster", "DE06123456780000000005", 18_000, "SAL-11-002"))
}

/// An instant transfer: `instant_v09.xml`.
pub fn instant() -> Initiation {
    Initiation::new("MSG-2026-11-18-4", created(), debtor()).with_instant().with_transfer(to_erika())
}

/// A BIC.
pub fn bic(text: &str) -> Bic {
    Bic::parse(text).unwrap()
}

/// Writes `initiation` in the schema named `name`.
pub fn write(initiation: &Initiation, name: &str) -> Result<Document, WriteError> {
    pain001::write(initiation, schema(name))
}

/// The written document as text, which must be written.
pub fn written(initiation: &Initiation, name: &str) -> String {
    String::from_utf8(write(initiation, name).unwrap().into_xml()).unwrap()
}

/// A document of one euro to `name`, from the debtor of every vector.
pub fn transfer_to(name: &str) -> Initiation {
    let creditor = Account::new(name, iban("DE17123456780000000001"));
    Initiation::new("MSG-1", created(), debtor())
        .with_transfer(CreditTransfer::new(creditor, Decimal::new(100, 2).unwrap()))
}

/// A document of `transfer` alone.
pub fn with_transfer(transfer: CreditTransfer) -> Initiation {
    Initiation::new("MSG-1", created(), debtor()).with_transfer(transfer)
}

/// The refusal of `character` at `position` of `field`.
pub fn invalid(field: &'static str, character: char, position: usize) -> Result<(), WriteError> {
    Err(WriteError::InvalidCharacter { field, character: InvalidCharacter { character, position } })
}

/// Whether `initiation` can be written in pain.001.001.09 with the default
/// character set.
pub fn outcome(initiation: &Initiation) -> Result<(), WriteError> {
    outcome_with(initiation, CharacterSet::default())
}

/// Whether `initiation` can be written in pain.001.001.09 with `characters`.
pub fn outcome_with(initiation: &Initiation, characters: CharacterSet) -> Result<(), WriteError> {
    pain001::write_with(initiation, schema("pain.001.001.09"), characters).map(|_| ())
}

/// A transfer with the characters German banks accept beyond the basic set,
/// in every text: `german_v09.xml`.
pub fn german() -> Initiation {
    let creditor = Account::new("Müller & Söhne", iban("DE76123456780000000006"));
    let transfer = CreditTransfer::new(creditor, Decimal::new(4_200, 2).unwrap())
        .with_remittance(Remittance::Unstructured("Grüße an Ärzte, Öl und Übungen".to_owned()));
    Initiation::new("MSG-2026-11-18-5", created(), Account::new("Jörg Weiß", iban("DE89370400440532013000")))
        .with_transfer(transfer)
}
