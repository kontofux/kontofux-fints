//! SEPA direct debits: submit a single debit (`HKDSE`, B2B `HKBSE`) or a
//! batch (`HKDME`, `HKBME`), list the pending ones (`HKDBS`, `HKBBS`,
//! `HKDMB`, `HKBMB`), change a pending single debit (`HKDSA`, `HKBSA`) and
//! cancel a pending debit or batch (`HKDSL`, `HKBSL`, `HKDML`, `HKBML`)
//! [Messages C.10.2.5, C.10.2.6, C.10.3.2, C.10.3.3]; and the payer's side,
//! the debits that can be returned (`HKDSB`) and the return of one
//! (`HKDSW`) [Messages C.10.2.5.2, C.10.2.5.3].
//!
//! As with transfers, the operations carry the pain.008 document from the
//! application or a companion crate (`kontofux-fints-formats`) and never
//! read it: the scheme ([`DebitScheme`]) names the business transaction,
//! and the document must say the same (`<LclInstrm><Cd>` `CORE` or `B2B`).
//! The collection date is in the document: every FinTS direct debit is a
//! dated one ([Messages C.10.2.5.4]). The Verification of Payee goes with
//! the orders a bank lists in `HIVPPS` ("VOP-pflichtiger
//! Zahlungsverkehrsauftrag" [VOP D]), as for every order; banks list their
//! credit transfers there, and debit files are "grundsätzlich nicht
//! VOP-pflichtig" [VOP E.8.3.3], so a direct debit normally goes without.
//!
//! The creditor's debits are collected for the account holder as creditor, which needs a
//! collection agreement with the bank; without one the UPD do not permit
//! the transactions ([Messages C.10.2.5]: "Sofern diese Voraussetzung
//! nicht gegeben ist, ist dem Kunden in den UPD die Ausführung dieses
//! Geschäftsvorfalls nicht zu gestatten"), and they are refused before
//! sending.
//!
//! Every operation picks the business transaction of its scheme
//! ([`DebitScheme`]) in the highest version the bank offers; the CORE and
//! B2B segments of a transaction have the same elements.

mod batch;
mod cancel;
mod list;
mod listed;
mod modify;
mod returned;
mod single;

pub use self::batch::BatchDirectDebit;
pub use self::cancel::{CancelDebitBatch, CancelDirectDebit};
pub use self::list::{DebitBatches, ScheduledDebits};
pub use self::listed::{Cancellation, ScheduledDebit, ScheduledDebitBatch};
pub use self::modify::ModifyDirectDebit;
pub use self::returned::{ReturnDirectDebit, ReturnReason, ReturnableDebit, ReturnableDebits};
pub use self::single::DirectDebit;
pub use crate::payload::DebitScheme;

use super::payment::{self};
use super::receipt::OrderReceipt;
use crate::dialog::plan::AnswerCx;
use crate::error::Error;
use crate::payload::SepaDocument;
use crate::v3::segment::EncodeError;
use crate::v3::segment::business::OrderId;

/// Refuses a document whose writer stated a local instrument other than
/// `scheme`'s [Messages C.10.2.5.4.1, C.10.3.2.2.1: "Als
/// LocalInstrumentSEPACode <LclInstrm><Cd> ist lediglich CORE für die
/// SEPA-Basislastschrift erlaubt"; C.10.2.6.2.1, C.10.3.3.2.1: "lediglich
/// B2B"]. A document without the statement (written by the application,
/// not through `kontofux-fints-formats`) is the application's
/// responsibility: the library does not read the XML.
fn same_scheme(document: &SepaDocument, scheme: DebitScheme) -> Result<(), Error> {
    match document.debit_scheme() {
        Some(stated) if stated != scheme => {
            Err(Error::Invalid(EncodeError::Inconsistent { field: "local_instrument" }))
        }
        _ => Ok(()),
    }
}

/// "Auftragsidentifikation" of a listed debit or batch, which the change
/// and the cancellation must name ("M" [Messages C.10.2.5.4.4,
/// C.10.2.5.4.7]): a debit listed without one cannot be changed or
/// cancelled by FinTS.
fn order_id(order_id: Option<&crate::types::OrderId>) -> Result<OrderId, Error> {
    let order_id = order_id.ok_or(Error::Invalid(EncodeError::Missing { field: "order_id" }))?;
    OrderId::new(order_id.as_str()).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "order_id" }))
}

/// The receipt of a debit order: the order id the bank's data segment names,
/// or else the one of the debit or batch the request acted on (a
/// cancellation, which no data segment answers), or else the processing
/// reference of 3070.
fn receipt(answer: &AnswerCx<'_, '_>, order_id: Option<OrderId>) -> OrderReceipt {
    let acted_on = || answer.acted_on().and_then(|id| OrderId::new(id).ok());
    payment::receipt(answer, order_id.or_else(acted_on).as_ref())
}
