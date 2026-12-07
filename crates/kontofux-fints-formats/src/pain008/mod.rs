//! ISO 20022 pain.008: the customer direct debit initiation, the document
//! a SEPA direct debit is submitted as.
//!
//! # Which schema
//!
//! As for [`crate::pain001`]: the bank lists the schemas it accepts (in
//! FinTS the SEPA descriptors of `HISPAS`, "SEPA Lastschrift Kunde-Bank"
//! [Messages C.10.2.5.4.1]); [`choose`] picks the best of [`SUPPORTED`]
//! both sides have, and the document is submitted under the bank's spelling
//! of the name. [`SUPPORTED`] are the schemas of the German banking
//! industry's validation subsets: pain.008.001.08 (GBIC 5, DFÜ agreement,
//! appendix 3, version 26.11, 2.2.2) and pain.008.001.02 (GBIC 3), which
//! older bank systems still list.
//!
//! # What is written
//!
//! ISO 20022 with the profile of the German banking industry (DFÜ
//! agreement, appendix 3, 2.2.2, cited `[DK 2.2.2.x]`) and what FinTS adds
//! ([Messages C.10.2.5], [Messages C.10.3.2]). One group header and one
//! payment information block (FinTS allows no more), with one direct debit
//! transaction per [`DirectDebit`]; amounts in euro. All debits of a
//! document therefore share the creditor, the scheme, the sequence type,
//! the collection date and the creditor identifier.
//!
//! - **Scheme and sequence.** `PmtTpInf` on the payment information level
//!   with the service level `SEPA`, the local instrument `CORE` or `B2B`
//!   ([`LocalInstrument`]) and the sequence type ([`SequenceType`]).
//! - **Collection date.** `ReqdColltnDt`, always given: every FinTS direct
//!   debit is a dated one ([Messages C.10.2.5.4]).
//! - **Creditor.** `Cdtr` by name, `CdtrAcct` by IBAN, `CdtrAgt` by BIC or
//!   the constant `NOTPROVIDED`; `ChrgBr` `SLEV`; the creditor identifier
//!   once, on the payment information level (`CdtrSchmeId` with the scheme
//!   name `SEPA`, [DK 2.2.2.5]).
//! - **Debtor's bank.** By BIC, or `NOTPROVIDED` without one ([DK
//!   2.2.2.6]), also for a debtor outside the EEA: the EPC rulebooks ask
//!   for the BIC there "only when the Creditor PSP explicitly requests"
//!   it ([EPC016-06 SDD Core Rulebook 2025 v1.0, 4.8.26 AT-D002], the B2B
//!   rulebook EPC222-07 alike), which only the creditor's bank knows.
//! - **Each debit.** `EndToEndId` (`NOTPROVIDED` without one), the amount,
//!   the mandate (`MndtId`, `DtOfSgntr`; an amended mandate with
//!   `AmdmntInd` `true` and `AmdmntInfDtls`, [DK 2.2.2.7], [DK 2.2.2.8]),
//!   the debtor's bank (BIC or `NOTPROVIDED`), name, postal address where
//!   given, IBAN, the ultimate debtor, purpose and remittance information.
//! - **Control sums.** `CtrlSum` in the group header and the payment
//!   information block, always: FinTS asks for it "zwecks späterer besserer
//!   Identifikation der SEPA-Sammellastschrift bei einer Bestandsabfrage"
//!   [Messages C.10.3.2.2.1]; the document's sum is
//!   [`Document::control_sum_cents`].
//! - **Batch booking.** `BtchBookg` only when asked for.
//! - **Initiating party** and **payment information identification** are
//!   the creditor's name and the message identification.
//!
//! The writer is strict, as the pain.001 writer is. It refuses, before
//! producing anything:
//!
//! - a character outside the chosen [`CharacterSet`] in a name (creditor,
//!   debtor, ultimate parties, the original creditor of an amendment), the
//!   unstructured remittance or an address;
//! - an identification (message, end-to-end, mandate, original mandate) or
//!   creditor reference outside the basic set or against the slash rules
//!   ([`crate::charset::check_reference`]);
//! - a purpose or category purpose code that is not four upper-case letters
//!   or digits, a country code that is not two upper-case letters
//!   ([`WriteError::Code`]);
//! - texts over their length (names 70, unstructured remittance 140,
//!   identifications 35, street 70, town 35, building number and post code
//!   16 characters), empty, or only blanks;
//! - an amount outside 0.01 to 999 999 999.99 euro or with more than two
//!   decimal places;
//! - a debtor whose bank is outside the EU/EEA (by the country of the
//!   IBAN) without a postal address: "The allocation of this element group
//!   is mandatory for payments when the debtor's address is in a state
//!   beyond the EU/EEA" ([DK 2.2.2.6]; FinTS still names the older limit of
//!   1000 euro, [Messages C.10.2.5.4.1] "Gemäß GTVO …"; the DK rule is the
//!   current one) ([`WriteError::Missing`] `PstlAdr`);
//! - an amendment that names no change ([`WriteError::Missing`]
//!   `AmdmntInfDtls`: "Mandatory if AmendmentIndicator = True");
//! - a creation time that is not a time of day, a document without a debit.
//!
//! # Canonical form
//!
//! The form of [`crate::pain001`], byte for byte: UTF-8 with the
//! declaration, `<Document xmlns="…">`, one element per line indented by
//! two blanks, the element order of the schema, amounts with two decimal
//! places and `Ccy="EUR"`, only `&` escaped of the German set. The test
//! vectors under `tests/vectors/pain008/` are this form.
//!
//! # Character set
//!
//! As for [`crate::pain001`]: [`write()`] uses [`CharacterSet::Dk`],
//! [`write_with`] takes the policy explicitly; nothing is replaced.

use crate::charset::CharacterSet;
use crate::diag::WriteError;
use crate::iso20022::{self, Message, Schema};

mod address;
mod mandate;
mod model;
mod write;

pub use self::address::PostalAddress;
pub use self::mandate::{Amendment, CreditorId, Mandate, OriginalDebtorAccount};
pub use self::model::{DirectDebit, Initiation, SequenceType};
pub use crate::pain::{
    Account, Created, Document, DocumentKind, LocalInstrument, NOT_PROVIDED, Remittance, WriteOptions,
};

/// The schemas the writer produces, best first: the current version of the
/// DFÜ agreement (pain.008.001.08, GBIC 5) and the 2009 version
/// (pain.008.001.02, GBIC 3) that older bank systems still ask for.
pub const SUPPORTED: [Schema; 2] = [Schema::known(Message::Pain008, 1, 8), Schema::known(Message::Pain008, 1, 2)];

/// Picks the schema to write from the schema names a bank accepts: the best
/// of [`SUPPORTED`] that the bank lists, and the position of the bank's
/// spelling of it in `offered` ([`iso20022::choose`]).
pub fn choose<S: AsRef<str>>(offered: &[S]) -> Option<(Schema, usize)> {
    iso20022::choose(&SUPPORTED, offered)
}

/// Writes `initiation` as a pain.008 document in `schema`, which must be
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

/// Writes `initiation` as a pain.008 document in `schema`, which must be
/// one of [`SUPPORTED`], allowing names, remittance texts and addresses the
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
    if initiation.debits().is_empty() {
        return Err(WriteError::Empty);
    }
    let (xml, total_cents) = write::document(initiation, schema, options)?;
    let (transactions, kind) = (initiation.debits().len(), DocumentKind::DirectDebit(initiation.instrument()));
    Ok(Document { schema, xml, total_cents, transactions, kind, execution_date: None })
}
