//! ISO 20022 pain.001: the customer credit transfer initiation, the
//! document a SEPA transfer is submitted as.
//!
//! # Which schema
//!
//! A bank accepts certain schemas and lists them (in FinTS: the SEPA
//! descriptors of its parameter data, [Messages D "Unterstützte SEPA pain
//! messages"], which may use the older spellings `sepade.pain.001.001.02.xsd`
//! or a URI). The writer produces the schemas in [`SUPPORTED`]; [`choose`]
//! picks the best one both sides have. Submit the document under the bank's
//! own spelling of the schema name.
//!
//! # What is written
//!
//! The rules are ISO 20022 with the profile of the German banking industry
//! (DFÜ agreement, appendix 3, 2.2.1 for pain.001.001.09) and what FinTS
//! adds ([Messages C.10.2], [Messages C.10.3]). One document with one group
//! header and one payment information block (FinTS allows no more), with
//! one credit transfer transaction per [`CreditTransfer`]; amounts are in
//! euro. All transfers of a document therefore share the execution date,
//! the batch booking request, the instant flag and the category purpose.
//!
//! - **Execution date.** The schema requires one. A transfer without a date
//!   says `1999-01-01`, which FinTS prescribes for orders that are not
//!   scheduled ([Messages C.10.2.1], [Messages C.10.2.9.1]); a scheduled
//!   transfer carries its date.
//! - **Instant.** An instant transfer carries the local instrument `INST`,
//!   which an ordinary SEPA transfer must not carry (appendix 3, 2.2.1.5 and
//!   2.2.4.1). In FinTS it is submitted with its own business transaction
//!   (HKIPZ, HKIPM, [Messages C.10.2.9]). The DK variant pain.001.003.03
//!   has no local instrument: an instant transfer in it is refused
//!   ([`WriteError::NotAllowed`]).
//! - **Batch booking.** `BtchBookg` is written only when asked for; FinTS
//!   books single orders one by one in any case and forbids `false` without
//!   an agreement with the bank ([Messages C.10.2]).
//! - **Debtor's bank.** Without a BIC the debtor agent is the constant
//!   `NOTPROVIDED` (appendix 3, 2.2.1.5); the creditor agent is left out.
//! - **Payment information identification** and **initiating party** are
//!   the message identification and the debtor's name.
//! - **Ultimate parties.** An ultimate debtor
//!   ([`Initiation::with_ultimate_debtor`]) is written once, on the
//!   payment information level (`PmtInf/UltmtDbtr`), for all transfers; an
//!   ultimate creditor ([`CreditTransfer::with_ultimate_creditor`]) per
//!   transfer (`UltmtCdtr`). Both are names, checked like the names of
//!   debtor and creditor.
//!
//! The writer is strict. It refuses, before producing anything:
//!
//! - a character outside the character set the caller chose for the
//!   document ([`CharacterSet`], see below) in a name or the unstructured
//!   remittance; nothing is replaced silently;
//! - an identification (message, end-to-end) or creditor reference with a
//!   character outside the basic SEPA set, whatever the policy (appendix 3,
//!   2.3.1: the schema restricts identifications by a pattern), or that
//!   starts or ends with `/` or contains `//`
//!   ([`crate::charset::check_reference`]);
//! - a purpose or category purpose code that is not four upper-case
//!   letters or digits ([`WriteError::Code`]);
//! - a creation time that is not a time of day ([`WriteError::InvalidTime`]);
//! - texts over their length (names 70, unstructured remittance 140,
//!   message and end-to-end identification and creditor reference 35
//!   characters), or empty, or only blanks (appendix 3, 2.1);
//! - an amount that is not between 0.01 and 999 999 999.99 euro or has
//!   more than two decimal places (a value such as `1.500` has two);
//! - a document without a transfer.
//!
//! # Canonical form
//!
//! The same input always gives the same bytes:
//!
//! - UTF-8, the declaration `<?xml version="1.0" encoding="UTF-8"?>`, then
//!   `<Document xmlns="…">` with the namespace of the schema and no other
//!   attribute;
//! - one element per line, indented by two blanks per level, lines ended by
//!   a line feed, also after the last;
//! - the element order of the schema, no optional element without content;
//! - amounts with a point and exactly two decimal places, `Ccy="EUR"`;
//!   `CreDtTm` as `YYYY-MM-DDThh:mm:ss` without a zone;
//! - characters as they are, `'`, `*`, `$`, `%` and the umlauts included;
//!   only `&` (of the German set) is escaped in element content, as
//!   `&amp;`.
//!
//! # Character set
//!
//! Which characters names and remittance texts may use is a policy the
//! caller chooses explicitly ([`write_with`]): [`CharacterSet::Dk`], the
//! set German banks accept (appendix 3, 2.1: the basic SEPA set and
//! `ä ö ü Ä Ö Ü ß & * $ %`), is the default of [`write()`]; [`CharacterSet::Epc`],
//! the basic set only, is the strict choice for documents that must pass
//! every bank of the scheme unchanged. Under either policy a character
//! outside the set is an error naming the field
//! ([`WriteError::InvalidCharacter`]); converting text, for example with
//! [`crate::charset::convert`], is the caller's explicit decision.
//!
//! The test vectors under `tests/vectors/pain001/` are this form, byte for
//! byte.
//!
//! # Reading
//!
//! [`read`] reads a document back into the same model: one a bank lists
//! with an order it holds (a standing order, a scheduled transfer
//! [Messages C.10.2.2.3, C.10.2.3.4]), in any of the schemas of
//! [`READABLE`]. It is untrusted input, bounded and tolerant like the camt
//! reader ([`crate::camt`]): what the model has no place for (counts, sums,
//! the service level, addresses) is not kept; an unknown element of the
//! block or of a transaction is reported; a missing name is empty and an
//! invalid BIC absent, both reported; a transaction whose amount is not one
//! in euro or whose payee's IBAN is not valid is left out and reported
//! ([`DiagnosticKind::Unreadable`]), as
//! is a second payment information block. A document without group header,
//! payment information block, creation time or a valid debtor IBAN is
//! [`ReadError::Malformed`]. Texts are read without surrounding blanks;
//! several unstructured remittance lines are joined; `1999-01-01` and
//! `NOTPROVIDED` read as "none", as the writer writes them.

use crate::charset::CharacterSet;
use crate::diag::{DiagnosticKind, LimitKind, Limits, Location, Read, ReadError, Recorder, WriteError};
use crate::iso20022::{self, Message, Schema};
use crate::xml::{self, Reader};

mod model;
mod read;
mod write;

pub use self::model::{CreditTransfer, Initiation};
pub use crate::pain::{Account, Created, Document, DocumentKind, NOT_PROVIDED, Remittance, WriteOptions};

/// The schemas the writer produces, best first: the current ISO version,
/// the version before it, and the variant of the German banking industry
/// that older bank systems still ask for.
pub const SUPPORTED: [Schema; 3] = [
    Schema::known(Message::Pain001, 1, 9),
    Schema::known(Message::Pain001, 1, 3),
    Schema::known(Message::Pain001, 3, 3),
];

/// The schemas [`read`] reads, best first: those of [`SUPPORTED`] and the
/// earlier variant of the German banking industry, which older bank systems
/// still list orders in.
pub const READABLE: [Schema; 4] = [
    Schema::known(Message::Pain001, 1, 9),
    Schema::known(Message::Pain001, 1, 3),
    Schema::known(Message::Pain001, 3, 3),
    Schema::known(Message::Pain001, 2, 3),
];

/// Reads a pain.001 document (see [Reading](self#reading)).
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format
/// ([`ReadError::NotRecognised`]), a schema not in [`READABLE`]
/// ([`ReadError::UnsupportedSchema`]), broken beyond what the reader
/// tolerates ([`ReadError::Malformed`]), or beyond `limits`. What is read
/// despite deviations comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Initiation>, ReadError> {
    if document.len() > limits.max_len {
        return Err(ReadError::TooLarge(LimitKind::Len));
    }
    let document = xml::utf8(document)?;
    let mut xml = Reader::new(&document, limits);
    xml::check_root(&xml.root()?, &READABLE)?;
    let mut recorder = Recorder::new(limits);
    let mut initiation = None;
    while let Some(start) = xml.next_child()? {
        if start.name == "CstmrCdtTrfInitn" && initiation.is_none() {
            initiation = Some(read::initiation(&mut xml, &mut recorder)?);
        } else {
            recorder.report(DiagnosticKind::UnknownField, Some(start.line), format!("Document/{}", start.name));
            xml.skip(start)?;
        }
    }
    xml.finish()?;
    let initiation = initiation.ok_or(ReadError::Malformed(Location::new(None, "Document/CstmrCdtTrfInitn")))?;
    Ok(recorder.finish(initiation))
}

/// Picks the schema to write from the schema names a bank accepts: the best
/// of [`SUPPORTED`] that the bank lists, and the position of the bank's
/// spelling of it in `offered` ([`iso20022::choose`]).
pub fn choose<S: AsRef<str>>(offered: &[S]) -> Option<(Schema, usize)> {
    iso20022::choose(&SUPPORTED, offered)
}

/// Writes `initiation` as a pain.001 document in `schema`, which must be
/// one of [`SUPPORTED`], with the German banks' character set
/// ([`CharacterSet::Dk`]): [`write_with`] and the default policy.
///
/// See the module documentation for what is refused.
///
/// # Errors
///
/// [`WriteError`] naming the field that cannot be written (see above).
pub fn write(initiation: &Initiation, schema: Schema) -> Result<Document, WriteError> {
    write_with(initiation, schema, CharacterSet::default())
}

/// Writes `initiation` as a pain.001 document in `schema`, which must be
/// one of [`SUPPORTED`], allowing names and remittance texts the
/// characters of `characters` and no others.
///
/// See the module documentation for what is refused.
///
/// # Errors
///
/// [`WriteError`] naming the field that cannot be written (see above).
pub fn write_with(
    initiation: &Initiation,
    schema: Schema,
    options: impl Into<WriteOptions>,
) -> Result<Document, WriteError> {
    let options = options.into();
    if !SUPPORTED.contains(&schema) {
        return Err(WriteError::UnsupportedSchema(schema.to_string()));
    }
    if initiation.transfers().is_empty() {
        return Err(WriteError::Empty);
    }
    // The DK variant pain.001.003.03 predates SEPA Instant: its
    // `PaymentTypeInformationSCT1` has `InstrPrty`, `SvcLvl` and `CtgyPurp`
    // only, no `LclInstrm` (schema of DFÜ agreement appendix 3, version
    // 2.7), so an instant transfer cannot be expressed in it.
    if initiation.is_instant() && schema == Schema::known(Message::Pain001, 3, 3) {
        return Err(WriteError::NotAllowed { field: "PmtTpInf/LclInstrm" });
    }
    let (xml, total_cents) = write::document(initiation, schema, options)?;
    let transactions = initiation.transfers().len();
    let execution_date = initiation.execution_date();
    Ok(Document { schema, xml, total_cents, transactions, kind: DocumentKind::CreditTransfer, execution_date })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Bic, Date, Decimal, Iban};

    fn account(name: &str) -> Account {
        Account::new(name, Iban::parse("DE89370400440532013000").unwrap())
    }

    fn created() -> Created {
        Created { date: Date::new(2026, 11, 18).unwrap(), hour: 12, minute: 0, second: 5 }
    }

    #[test]
    fn the_supported_schemas_read_back_from_their_names() {
        let names: Vec<String> = SUPPORTED.iter().map(Schema::to_string).collect();
        assert_eq!(names, ["pain.001.001.09", "pain.001.001.03", "pain.001.003.03"]);
        for schema in SUPPORTED {
            assert_eq!(Schema::parse(&schema.namespace()), Some(schema));
        }
    }

    #[test]
    fn the_schema_is_negotiated_from_what_the_bank_lists() {
        let offered = [
            "urn:iso:std:iso:20022:tech:xsd:pain.008.001.08",
            "urn:iso:std:iso:20022:tech:xsd:pain.001.001.03",
            "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09",
        ];
        let (schema, position) = choose(&offered).unwrap();
        assert_eq!((schema.to_string().as_str(), position), ("pain.001.001.09", 2));
        assert!(choose(&offered[..1]).is_none());
    }

    #[test]
    fn a_document_is_described_by_plain_values() {
        let transfer = CreditTransfer::new(
            account("Erika Mustermann").with_bic(Bic::parse("COBADEFF").unwrap()),
            Decimal::new(1250, 2).unwrap(),
        )
        .with_remittance(Remittance::Unstructured("Rechnung 42".to_owned()))
        .with_end_to_end_id("RE-42")
        .with_purpose_code("GDDS");
        let initiation = Initiation::new("MSG-1", created(), account("Max Mustermann"))
            .with_transfer(transfer.clone())
            .with_execution_date(Date::new(2026, 12, 1).unwrap())
            .with_batch_booking(false)
            .with_category_purpose("SUPP");
        assert_eq!(initiation.category_purpose(), Some("SUPP"));
        assert_eq!(initiation.message_id(), "MSG-1");
        assert_eq!(initiation.created().hour, 12);
        assert_eq!(initiation.debtor().name(), "Max Mustermann");
        assert_eq!(initiation.execution_date().unwrap().to_string(), "2026-12-01");
        assert_eq!(initiation.batch_booking(), Some(false));
        assert_eq!(initiation.transfers(), std::slice::from_ref(&transfer));
        assert_eq!(transfer.amount().to_minor_units(2), Some(1250));
        assert_eq!((transfer.end_to_end_id(), transfer.purpose_code()), (Some("RE-42"), Some("GDDS")));
        assert_eq!(transfer.creditor().bic().unwrap().as_str(), "COBADEFF");
        // Names, IBANs and purposes are not printed.
        let debug = format!("{initiation:?}");
        assert!(!debug.contains("Mustermann") && !debug.contains("Rechnung") && !debug.contains("0532"), "{debug}");
        assert!(debug.contains("Unstructured(11 chars)"), "{debug}");
    }

    #[test]
    fn the_writer_refuses_an_empty_document_and_other_schemas() {
        let empty = Initiation::new("MSG-1", created(), account("Max Mustermann"));
        assert_eq!(write(&empty, SUPPORTED[0]), Err(WriteError::Empty));
        let filled = empty.with_transfer(CreditTransfer::new(account("Erika Mustermann"), Decimal::new(1, 2).unwrap()));
        let unsupported = Schema::parse("pain.001.001.02").unwrap();
        assert_eq!(write(&filled, unsupported), Err(WriteError::UnsupportedSchema("pain.001.001.02".to_owned())));
        let document = write(&filled, SUPPORTED[0]).unwrap();
        assert_eq!(document.schema(), SUPPORTED[0]);
    }

    #[test]
    fn an_invalid_creation_time_is_refused() {
        let late = Created { hour: 24, ..created() };
        let initiation = Initiation::new("MSG-1", late, account("Max Mustermann"))
            .with_transfer(CreditTransfer::new(account("Erika Mustermann"), Decimal::new(1, 2).unwrap()));
        assert_eq!(write(&initiation, SUPPORTED[0]), Err(WriteError::InvalidTime));
    }

    #[test]
    fn ultimate_parties_are_not_printed() {
        let transfer = CreditTransfer::new(account("Erika Mustermann"), Decimal::new(1, 2).unwrap())
            .with_ultimate_creditor("Tochter AG");
        let initiation = Initiation::new("MSG-1", created(), account("Max Mustermann"))
            .with_ultimate_debtor("Holding GmbH")
            .with_transfer(transfer.clone());
        assert_eq!(
            (initiation.ultimate_debtor(), transfer.ultimate_creditor()),
            (Some("Holding GmbH"), Some("Tochter AG"))
        );
        let debug = format!("{initiation:?}");
        assert!(!debug.contains("Holding") && !debug.contains("Tochter"), "{debug}");
    }
}
