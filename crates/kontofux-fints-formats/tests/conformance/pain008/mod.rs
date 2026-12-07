//! The pain.008 writer: ISO 20022 customer direct debit initiation with the
//! rules of the German banking industry, DFÜ agreement, appendix 3,
//! version 26.11, 2.2.2 (cited as `[DK 2.2.2.x]`; the character set and
//! text rules of [DK 2.1], [DK 2.3]), and what FinTS adds for the documents
//! it carries ([Messages C.10.2.5], [Messages C.10.2.6], [Messages
//! C.10.3.2], [Messages C.10.3.3]).
//!
//! Expected documents: `tests/vectors/pain008/`, in the writer's canonical
//! form (`kontofux_fints_formats::pain008`, "Canonical form"), each valid
//! against the DK's validation subset of its schema (`schema.rs`).
//!
//! | Module | Rules |
//! |---|---|
//! | `canonical` | exact documents: CORE and B2B, every sequence type, batch, amendments, addresses, both schema versions |
//! | `creditor` | the creditor identifier: shape and check digits |
//! | `mandate` | mandate identification and date, amendment details |
//! | `strict` | characters, lengths, codes, amounts, the debtor's address, empty documents |
//! | `negotiation` | the schema from the bank's list |
//! | `schema` | validation against the XSDs |

mod canonical;
mod creditor;
mod mandate;
mod negotiation;
mod schema;
mod strict;

use kontofux_fints_formats::charset::{CharacterSet, InvalidCharacter};
use kontofux_fints_formats::iso20022::Schema;
use kontofux_fints_formats::pain008::{
    self, Account, Amendment, Created, CreditorId, DirectDebit, Document, Initiation, LocalInstrument, Mandate,
    OriginalDebtorAccount, PostalAddress, Remittance, SequenceType,
};
use kontofux_fints_formats::{Bic, Decimal, WriteError};

use crate::support::{date, iban};

/// The Deutsche Bundesbank's creditor identifier for tests.
pub const CREDITOR_ID: &str = "DE98ZZZ09999999999";

/// A schema by its name.
pub fn schema(name: &str) -> Schema {
    Schema::parse(name).unwrap()
}

/// 18 November 2026, 12:00:05.
pub fn created() -> Created {
    Created { date: date(2026, 11, 18), hour: 12, minute: 0, second: 5 }
}

/// A creditor identifier, which must be valid.
pub fn creditor_id(text: &str) -> CreditorId {
    CreditorId::new(text).unwrap()
}

/// The creditor of every vector, with its BIC.
pub fn creditor() -> Account {
    Account::new("Sportverein Musterstadt e.V.", iban("DE89370400440532013000")).with_bic(bic("COBADEFFXXX"))
}

/// A BIC.
pub fn bic(text: &str) -> Bic {
    Bic::parse(text).unwrap()
}

/// The mandate `id`, signed on 15 January 2026.
pub fn mandate(id: &str) -> Mandate {
    Mandate::new(id, date(2026, 1, 15))
}

/// A document of the creditor to be collected on 1 December 2026, without
/// debits: CORE and RCUR by default.
pub fn initiation(message_id: &str) -> Initiation {
    Initiation::new(message_id, created(), creditor(), creditor_id(CREDITOR_ID), date(2026, 12, 1))
}

/// 48.00 euro from Erika Mustermann under `MANDAT-2026-001` for
/// "Mitgliedsbeitrag 2027".
pub fn from_erika() -> DirectDebit {
    DirectDebit::new(
        Account::new("Erika Mustermann", iban("DE17123456780000000001")),
        Decimal::new(4_800, 2).unwrap(),
        mandate("MANDAT-2026-001"),
    )
    .with_end_to_end_id("BEITRAG-2026-12")
    .with_remittance(Remittance::Unstructured("Mitgliedsbeitrag 2027".to_owned()))
}

/// The first collection of a CORE mandate: `core_first_v08.xml`,
/// `core_first_v02.xml`.
pub fn core_first() -> Initiation {
    initiation("MSG-2026-11-18-11").with_sequence(SequenceType::First).with_debit(from_erika())
}

/// A one-off B2B collection with references, purpose and ultimate parties:
/// `b2b_oneoff_v08.xml`.
pub fn b2b_one_off() -> Initiation {
    let debtor = Account::new("Müller & Söhne GmbH", iban("DE76123456780000000006")).with_bic(bic("BANKDEFFXXX"));
    let debit =
        DirectDebit::new(debtor, Decimal::new(125_000, 2).unwrap(), Mandate::new("B2B-MANDAT-42", date(2026, 3, 2)))
            .with_end_to_end_id("RE-2026-0042")
            .with_ultimate_debtor("Müller Logistik KG")
            .with_purpose_code("GDDS")
            .with_remittance(Remittance::CreditorReference("RF18539007547034".to_owned()));
    let creditor = Account::new("Sportverein Musterstadt e.V.", iban("DE89370400440532013000"));
    Initiation::new("MSG-2026-11-18-12", created(), creditor, creditor_id(CREDITOR_ID), date(2026, 12, 1))
        .with_instrument(LocalInstrument::B2b)
        .with_sequence(SequenceType::OneOff)
        .with_ultimate_creditor("Musterstadt Holding GmbH")
        .with_debit(debit)
}

/// A member's fee of a recurring series.
pub fn fee(name: &str, account: &str, cents: i64, mandate_id: &str, signed: (u16, u8, u8), id: &str) -> DirectDebit {
    let (year, month, day) = signed;
    DirectDebit::new(
        Account::new(name, iban(account)),
        Decimal::new(cents, 2).unwrap(),
        Mandate::new(mandate_id, date(year, month, day)),
    )
    .with_end_to_end_id(id)
    .with_remittance(Remittance::Unstructured("Mitgliedsbeitrag Dezember".to_owned()))
}

/// Two recurring collections in one batch booking: `batch_v08.xml`.
pub fn batch() -> Initiation {
    initiation("MSG-2026-11-18-13")
        .with_batch_booking(true)
        .with_debit(fee(
            "Erika Mustermann",
            "DE33123456780000000004",
            4_800,
            "MANDAT-0001",
            (2025, 3, 1),
            "BEITRAG-0001",
        ))
        .with_debit(fee("Moritz Muster", "DE06123456780000000005", 2_400, "MANDAT-0002", (2025, 4, 15), "BEITRAG-0002"))
}

/// A collection under an amended mandate: new mandate id, new creditor
/// identifier and name, debtor account at another bank:
/// `amendment_v08.xml`.
pub fn amended() -> Initiation {
    let amendment = Amendment::new()
        .with_original_mandate_id("MANDAT-ALT-7")
        .with_original_creditor_name("Turnverein Musterstadt")
        .with_original_creditor_id(creditor_id("DE09ZZZ00000000001"))
        .with_original_debtor_account(OriginalDebtorAccount::OtherBank);
    let debit = DirectDebit::new(
        Account::new("Erika Mustermann", iban("DE17123456780000000001")),
        Decimal::new(4_800, 2).unwrap(),
        mandate("MANDAT-NEU-7").with_amendment(amendment),
    )
    .with_end_to_end_id("BEITRAG-0007")
    .with_remittance(Remittance::Unstructured("Mitgliedsbeitrag Dezember".to_owned()));
    initiation("MSG-2026-11-18-14").with_debit(debit)
}

/// A collection after the debtor moved to another account at the same
/// bank: `same_bank_v08.xml`.
pub fn same_bank() -> Initiation {
    let amendment =
        Amendment::new().with_original_debtor_account(OriginalDebtorAccount::SameBank(iban("DE76123456780000000006")));
    let debit = DirectDebit::new(
        Account::new("Erika Mustermann", iban("DE17123456780000000001")),
        Decimal::new(4_800, 2).unwrap(),
        mandate("MANDAT-2026-001").with_amendment(amendment),
    )
    .with_end_to_end_id("BEITRAG-0008")
    .with_remittance(Remittance::Unstructured("Mitgliedsbeitrag Dezember".to_owned()));
    initiation("MSG-2026-11-18-16").with_debit(debit)
}

/// The address of the Swiss debtor.
pub fn zurich() -> PostalAddress {
    PostalAddress::new("CH", "Zürich").with_post_code("8001").with_street("Bahnhofstrasse", Some("1".to_owned()))
}

/// A one-off collection from a debtor outside the EU/EEA, with the address
/// it needs: `address_v08.xml`, `address_v02.xml`.
pub fn swiss() -> Initiation {
    let debit = DirectDebit::new(
        Account::new("Erika Mustermann", iban("CH9300762011623852957")),
        Decimal::new(3_000, 2).unwrap(),
        Mandate::new("MANDAT-CH-1", date(2026, 11, 2)),
    )
    .with_remittance(Remittance::Unstructured("Kursgebuehr".to_owned()))
    .with_debtor_address(zurich());
    initiation("MSG-2026-11-18-15").with_sequence(SequenceType::OneOff).with_debit(debit)
}

/// A document of `debit` alone.
pub fn with_debit(debit: DirectDebit) -> Initiation {
    initiation("MSG-1").with_debit(debit)
}

/// A document of one euro from `name`, under the vectors' mandate.
pub fn debit_from(name: &str) -> Initiation {
    let debtor = Account::new(name, iban("DE17123456780000000001"));
    with_debit(DirectDebit::new(debtor, Decimal::new(100, 2).unwrap(), mandate("MANDAT-1")))
}

/// Writes `initiation` in the schema named `name`.
pub fn write(initiation: &Initiation, name: &str) -> Result<Document, WriteError> {
    pain008::write(initiation, schema(name))
}

/// The written document as text, which must be written.
pub fn written(initiation: &Initiation, name: &str) -> String {
    String::from_utf8(write(initiation, name).unwrap().into_xml()).unwrap()
}

/// Whether `initiation` can be written in pain.008.001.08 with the default
/// character set.
pub fn outcome(initiation: &Initiation) -> Result<(), WriteError> {
    outcome_with(initiation, CharacterSet::default())
}

/// Whether `initiation` can be written in pain.008.001.08 with `characters`.
pub fn outcome_with(initiation: &Initiation, characters: CharacterSet) -> Result<(), WriteError> {
    pain008::write_with(initiation, schema("pain.008.001.08"), characters).map(|_| ())
}

/// The refusal of `character` at `position` of `field`.
pub fn invalid(field: &'static str, character: char, position: usize) -> Result<(), WriteError> {
    Err(WriteError::InvalidCharacter { field, character: InvalidCharacter { character, position } })
}
