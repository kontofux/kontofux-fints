//! The bridge to the `kontofux-fints` protocol library (feature `kontofux-fints`).
//!
//! The protocol library carries documents as opaque bytes with a format tag
//! and never interprets them; this crate reads and writes documents and
//! knows nothing of FinTS. The few lines that connect the two live here:
//!
//! - a received [`Payload`] is read as statements, in the reader its format
//!   tag names ([`read_statements`]);
//! - a statement request names the camt.052 versions that reader reads
//!   ([`statement_schemas`]);
//! - the pain.001 schema is chosen from the SEPA descriptors the bank lists
//!   in its parameter data ([`choose_pain001`]), and the pain.008 schema
//!   of a direct debit likewise ([`choose_pain008`]);
//! - a written pain.001 or pain.008 becomes the [`SepaDocument`] an order
//!   submits, under the bank's own spelling of the schema and with its sum
//!   ([`sepa_document`]);
//! - a securities order ([`Order`]) becomes the `SecuritiesOrder` operation
//!   with its MT 502, the depot and cash account of both taken from the
//!   same values ([`depot_account`], [`securities_order`],
//!   [`securities_order_with_clearing_account`]); the execution notice and
//!   settlement of a receipt, and the copy of an order, are read by their
//!   format tag ([`read_execution_notices`], [`read_settlements`],
//!   [`read_order_copies`]).
//!
//! The dependency points from here to `kontofux-fints`, not the other way: the
//! protocol core stays free of XML and of format knowledge, and this crate
//! stays usable without FinTS when the feature is off.

mod securities;
mod slot;

pub use self::slot::Slot;

use kontofux_fints::payload::{DebitScheme, Payload, PayloadFormat, RequestedExecution, SepaDocument};
use kontofux_fints::types::{Amount, Currency, Decimal, SepaDescriptor};

use crate::detect::{self, Format};
use crate::diag::{Limits, Read, ReadError};
use crate::iso20022::{Message, Schema};
use crate::model::Statement;
use crate::pain::{Document, DocumentKind};
#[cfg(doc)]
use crate::securities::Order;
use crate::{camt, mt940, pain001, pain008};

/// The format of a payload: what its tag says, or, for a tag the protocol
/// library has no name for, what the bytes look like.
pub fn format_of(payload: &Payload) -> Option<Format> {
    match payload.format() {
        PayloadFormat::Mt940 => Some(Format::Mt940),
        PayloadFormat::Mt942 => Some(Format::Mt942),
        PayloadFormat::Mt535 => Some(Format::Mt535),
        PayloadFormat::Mt536 => Some(Format::Mt536),
        PayloadFormat::Sepa(descriptor) => {
            Some(Schema::parse(descriptor.as_str()).map_or(Format::Xml, Format::Iso20022))
        }
        _ => detect::detect(payload.bytes()),
    }
}

/// Reads a statement payload (MT940, MT942, camt.052, camt.053 or camt.054) with the
/// reader for its format. Join the fragments of a paged response first.
///
/// A payload in another format is [`ReadError::NotRecognised`]; a camt
/// document in a schema the reader does not support is
/// [`ReadError::UnsupportedSchema`].
///
/// # Errors
///
/// [`ReadError::NotRecognised`] for a payload of another format; otherwise the errors of the reader
/// it uses.
pub fn read_statements(payload: &Payload, limits: &Limits) -> Result<Read<Vec<Statement>>, ReadError> {
    read_noting(payload, limits).map(|(read, _)| read)
}

/// [`read_statements`] with the camt entries whose status is not the bank's
/// word.
fn read_noting(payload: &Payload, limits: &Limits) -> Result<(Read<Vec<Statement>>, camt::UnstatedEntries), ReadError> {
    match format_of(payload) {
        Some(Format::Mt940 | Format::Mt942) => Ok((mt940::read(payload.bytes(), limits)?, Vec::new())),
        Some(Format::Iso20022(schema))
            if matches!(schema.message(), Message::Camt052 | Message::Camt053 | Message::Camt054) =>
        {
            if camt::SUPPORTED.contains(&schema) {
                camt::read_noting(payload.bytes(), limits)
            } else {
                Err(ReadError::UnsupportedSchema(schema.to_string()))
            }
        }
        _ => Err(ReadError::NotRecognised),
    }
}

/// As [`read_statements`], for a document the bank delivered in `slot` of
/// its answer: the slot decides the status of MT940/MT942 entries, a
/// document of the pending slot holds no booked entry, and a camt entry
/// without a status of its own is booked in the booked slot and pending in
/// the pending one [Messages C.2.1.1.1, C.2.3.1.1.1]. In the pending slot
/// so is one whose status the reader does not know; in the booked slot that
/// stays information, since it is not known to be on the account. A camt
/// status the reader knows is kept otherwise (a booked camt document may
/// announce pending entries; `INFO` and `FUTR` stay in both).
/// Each statement whose entries the slot changed gets a
/// [`DiagnosticKind::StatusFromSlot`](crate::DiagnosticKind::StatusFromSlot).
///
/// # Errors
///
/// As [`read_statements`].
pub fn read_statements_in(payload: &Payload, limits: &Limits, slot: Slot) -> Result<Read<Vec<Statement>>, ReadError> {
    let (mut read, unstated) = read_noting(payload, limits)?;
    let swift = matches!(format_of(payload), Some(Format::Mt940 | Format::Mt942));
    slot::apply(&mut read, &unstated, slot, swift, limits);
    Ok(read)
}

/// The camt.052 versions [`read_statements`] reads, as the SEPA
/// descriptors a statement request names ("Unterstützte camt-messages"
/// [Messages C.2.3.1.1.1], `Statement::camt_schemas`), in the order of
/// [`camt::SUPPORTED`]: newest first. The protocol library sends those the
/// bank lists, in the bank's spelling.
pub fn statement_schemas() -> Vec<SepaDescriptor> {
    camt::SUPPORTED
        .iter()
        .filter(|schema| schema.message() == Message::Camt052)
        .filter_map(|schema| SepaDescriptor::new(&schema.namespace()).ok())
        .collect()
}

/// Picks the pain.001 schema to write from the SEPA descriptors a bank
/// accepts (`BankParameters::sepa_descriptors`): the schema, and the bank's
/// descriptor for it.
pub fn choose_pain001(descriptors: &[SepaDescriptor]) -> Option<(Schema, &SepaDescriptor)> {
    let names: Vec<&str> = descriptors.iter().map(SepaDescriptor::as_str).collect();
    let (schema, position) = pain001::choose(&names)?;
    Some((schema, descriptors.get(position)?))
}

/// Picks the pain.008 schema to write from the SEPA descriptors a bank
/// accepts, as [`choose_pain001`] does for transfers: the schema, and the
/// bank's descriptor for it. A written pain.008 becomes a [`SepaDocument`]
/// with [`sepa_document`] like a pain.001.
pub fn choose_pain008(descriptors: &[SepaDescriptor]) -> Option<(Schema, &SepaDescriptor)> {
    let names: Vec<&str> = descriptors.iter().map(SepaDescriptor::as_str).collect();
    let (schema, position) = pain008::choose(&names)?;
    Some((schema, descriptors.get(position)?))
}

/// Wraps a written pain.001 or pain.008 as the document an order submits,
/// with the facts the protocol library checks it by, since it reads no XML:
/// the sum of its amounts (`SepaDocument::control_sum`), which a batch
/// order checks its stated total against or states where the bank requires
/// a sum; the number of its transactions (`SepaDocument::transactions`),
/// which must be one for a single direct debit; and the scheme of a direct
/// debit's local instrument (`SepaDocument::debit_scheme`), which must be
/// the order's; and the execution a transfer requests
/// (`SepaDocument::requested_execution`), which must be a day for a
/// scheduled transfer and none for the others. `descriptor` is the bank's descriptor from
/// [`choose_pain001`] or [`choose_pain008`]; `None` if it names another
/// schema than the document follows.
pub fn sepa_document(document: Document, descriptor: &SepaDescriptor) -> Option<SepaDocument> {
    if Schema::parse(descriptor.as_str()) != Some(document.schema()) {
        return None;
    }
    let sum = Decimal::new(document.control_sum_cents(), 2).ok()?;
    let sum = Amount { value: sum, currency: Currency::EUR };
    let transactions = u32::try_from(document.transactions()).ok()?;
    let scheme = match document.kind() {
        DocumentKind::CreditTransfer => None,
        DocumentKind::DirectDebit(pain008::LocalInstrument::Core) => Some(DebitScheme::Core),
        DocumentKind::DirectDebit(pain008::LocalInstrument::B2b) => Some(DebitScheme::B2b),
    };
    let execution = match document.execution_date() {
        Some(day) => RequestedExecution::On(day),
        None => RequestedExecution::AsSoonAsPossible,
    };
    let submitted = SepaDocument::new(descriptor.clone(), document.into_xml())
        .with_control_sum(sum)
        .with_transactions(transactions);
    Some(match scheme {
        Some(scheme) => submitted.with_debit_scheme(scheme),
        None => submitted.with_requested_execution(execution),
    })
}

pub use self::securities::{
    depot_account, read_execution_notices, read_order_copies, read_settlements, securities_order,
    securities_order_with_clearing_account,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(name: &str) -> SepaDescriptor {
        SepaDescriptor::new(name).unwrap()
    }

    #[test]
    fn a_payload_is_read_by_the_reader_its_format_names() {
        let limits = Limits::default();
        let mt940 = b"\r\n:20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n:62F:C261118EUR1,00\r\n-";
        let mt940 = Payload::new(PayloadFormat::Mt940, mt940.to_vec());
        assert_eq!(format_of(&mt940), Some(Format::Mt940));
        assert_eq!(read_statements(&mt940, &limits).unwrap().value[0].id(), Some("STARTUMSE"));

        let camt = descriptor("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08");
        let document = br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.052.001.08"><BkToCstmrAcctRpt>
            <Rpt><Id>R</Id></Rpt></BkToCstmrAcctRpt></Document>"#;
        let camt = Payload::new(PayloadFormat::Sepa(camt), document.to_vec());
        assert!(matches!(format_of(&camt), Some(Format::Iso20022(_))));
        assert_eq!(read_statements(&camt, &limits).unwrap().value[0].id(), Some("R"));
        let notification = descriptor("urn:iso:std:iso:20022:tech:xsd:camt.054.001.08");
        let document = br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.054.001.08"><BkToCstmrDbtCdtNtfctn>
            <Ntfctn><Id>N</Id></Ntfctn></BkToCstmrDbtCdtNtfctn></Document>"#;
        let notification = Payload::new(PayloadFormat::Sepa(notification), document.to_vec());
        assert_eq!(read_statements(&notification, &limits).unwrap().value[0].id(), Some("N"));

        // A version of camt.052 the reader was not written for is not read
        // on the assumption that nothing changed.
        let future = descriptor("urn:iso:std:iso:20022:tech:xsd:camt.052.001.13");
        let future = Payload::new(PayloadFormat::Sepa(future), b"<Document/>".to_vec());
        assert_eq!(read_statements(&future, &limits), Err(ReadError::UnsupportedSchema("camt.052.001.13".to_owned())));

        // Not a statement at all.
        let pdf = Payload::new(PayloadFormat::Pdf, b"%PDF-1.7".to_vec());
        assert_eq!(read_statements(&pdf, &limits), Err(ReadError::NotRecognised));
        let pain = Payload::new(PayloadFormat::Sepa(descriptor("pain.002.001.10")), Vec::new());
        assert_eq!(read_statements(&pain, &limits), Err(ReadError::NotRecognised));
        // A format the protocol library has no name for is looked at.
        let other = Payload::new(PayloadFormat::Other, b":20:STARTDISPE\r\n:34F:EURD0,00\r\n".to_vec());
        assert_eq!(format_of(&other), Some(Format::Mt942));
    }

    #[test]
    fn securities_statements_are_named_by_their_tag() {
        let holdings = Payload::new(PayloadFormat::Mt535, Vec::new());
        assert_eq!(format_of(&holdings), Some(Format::Mt535));
        let transactions = Payload::new(PayloadFormat::Mt536, Vec::new());
        assert_eq!(format_of(&transactions), Some(Format::Mt536));
        let limits = Limits::default();
        assert_eq!(read_statements(&holdings, &limits), Err(ReadError::NotRecognised), "not an account statement");
    }

    #[test]
    fn a_statement_request_names_every_camt_052_version_the_reader_reads() {
        let named: Vec<_> = statement_schemas().iter().map(|descriptor| descriptor.as_str().to_owned()).collect();
        assert_eq!(
            named,
            ["urn:iso:std:iso:20022:tech:xsd:camt.052.001.08", "urn:iso:std:iso:20022:tech:xsd:camt.052.001.02"],
            "camt.052 only (HKCAZ asks for camt.052), newest first"
        );
        for descriptor in statement_schemas() {
            let payload = Payload::new(PayloadFormat::Sepa(descriptor), Vec::new());
            assert!(matches!(format_of(&payload), Some(Format::Iso20022(schema)) if camt::SUPPORTED.contains(&schema)));
        }
    }

    #[test]
    fn the_pain_001_schema_comes_from_the_bank_s_descriptors() {
        let offered = [
            descriptor("urn:iso:std:iso:20022:tech:xsd:pain.008.001.08"),
            descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03"),
            descriptor("sepade.pain.001.001.09.xsd"),
        ];
        let (schema, chosen) = choose_pain001(&offered).unwrap();
        assert_eq!(schema.to_string(), "pain.001.001.09");
        // The bank's own spelling is what the order must name.
        assert_eq!(chosen.as_str(), "sepade.pain.001.001.09.xsd");
        assert!(choose_pain001(&offered[..1]).is_none());
    }
}
