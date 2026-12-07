//! The payment document of an order, written from its [`OrderSummary`] and
//! nothing else but the document's creation time and schema: whatever the
//! summary shows is what the document says.

use kontofux_fints::op::{DebitScheme, SepaDocument};
use kontofux_fints::types::{AccountRef, Bic, Iban, SepaDescriptor};
use kontofux_fints_formats::pain001::{self, Remittance};
use kontofux_fints_formats::{bridge, pain008};

use super::checks::{self, DocumentId};
use super::no_schema;
use super::summary::{OrderSummary, Payment};
use crate::error::{Error, Field, FieldError, FieldProblem};

/// The pain.001 document of a transfer's `summary`, in the schema the bank
/// spells `descriptor` [Messages C.10.1].
pub(super) fn pain001(
    summary: &OrderSummary,
    id: DocumentId,
    descriptor: &SepaDescriptor,
) -> Result<SepaDocument, Error> {
    let (iban, bic) = own(&summary.account)?;
    let debtor = with_bic(pain001::Account::new(summary.ordering_name.as_str(), iban), bic, pain001::Account::with_bic);
    let mut initiation = pain001::Initiation::new(summary.message_id.as_str(), checks::created(id), debtor);
    if let Some(date) = summary.execution {
        initiation = initiation.with_execution_date(date);
    }
    if summary.instant() {
        initiation = initiation.with_instant();
    }
    for payment in &summary.payments {
        initiation = initiation.with_transfer(credit_transfer(payment));
    }
    let (schema, descriptor) =
        bridge::choose_pain001(std::slice::from_ref(descriptor)).ok_or_else(|| no_schema(summary.kind))?;
    let document = pain001::write_with(&initiation, schema, write_options())?;
    bridge::sepa_document(document, descriptor).ok_or_else(|| no_schema(summary.kind))
}

/// The pain.008 document of a direct debit's `summary`, likewise.
pub(super) fn pain008(
    summary: &OrderSummary,
    id: DocumentId,
    descriptor: &SepaDescriptor,
) -> Result<SepaDocument, Error> {
    let terms = summary.collection.as_ref().ok_or_else(|| FieldError::new(Field::CreditorId, FieldProblem::Missing))?;
    let creditor_id = pain008::CreditorId::new(&terms.creditor_id)
        .map_err(|invalid| FieldError::new(Field::CreditorId, FieldProblem::Invalid(invalid)))?;
    let (iban, bic) = own(&summary.account)?;
    let creditor =
        with_bic(pain008::Account::new(summary.ordering_name.as_str(), iban), bic, pain008::Account::with_bic);
    let instrument = match terms.scheme {
        DebitScheme::B2b => pain008::LocalInstrument::B2b,
        _ => pain008::LocalInstrument::Core,
    };
    let mut initiation =
        pain008::Initiation::new(summary.message_id.as_str(), checks::created(id), creditor, creditor_id, terms.date)
            .with_instrument(instrument)
            .with_sequence(terms.sequence);
    for (index, payment) in summary.payments.iter().enumerate() {
        initiation = initiation.with_debit(direct_debit(payment).map_err(|error| error.in_transaction(index))?);
    }
    let (schema, descriptor) =
        bridge::choose_pain008(std::slice::from_ref(descriptor)).ok_or_else(|| no_schema(summary.kind))?;
    let document = pain008::write_with(&initiation, schema, write_options())?;
    bridge::sepa_document(document, descriptor).ok_or_else(|| no_schema(summary.kind))
}

/// One transfer of the document.
fn credit_transfer(payment: &Payment) -> pain001::CreditTransfer {
    let creditor = pain001::Account::new(payment.name.as_str(), payment.iban.clone());
    let creditor = with_bic(creditor, payment.bic.clone(), pain001::Account::with_bic);
    let mut written = pain001::CreditTransfer::new(creditor, payment.amount.value);
    if let Some(purpose) = &payment.purpose {
        written = written.with_remittance(Remittance::Unstructured(purpose.clone()));
    }
    if let Some(id) = &payment.end_to_end_id {
        written = written.with_end_to_end_id(id.as_str());
    }
    written
}

/// One debit of the document.
fn direct_debit(payment: &Payment) -> Result<pain008::DirectDebit, FieldError> {
    let mandate = payment.mandate.as_ref().ok_or_else(|| FieldError::new(Field::MandateId, FieldProblem::Missing))?;
    let debtor = pain008::Account::new(payment.name.as_str(), payment.iban.clone());
    let debtor = with_bic(debtor, payment.bic.clone(), pain008::Account::with_bic);
    let mandate = pain008::Mandate::new(mandate.id.as_str(), mandate.signed);
    let mut written = pain008::DirectDebit::new(debtor, payment.amount.value, mandate);
    if let Some(purpose) = &payment.purpose {
        written = written.with_remittance(pain008::Remittance::Unstructured(purpose.clone()));
    }
    if let Some(id) = &payment.end_to_end_id {
        written = written.with_end_to_end_id(id.as_str());
    }
    Ok(written)
}

/// The IBAN and BIC of the user's account; an account without IBAN cannot
/// take part in a SEPA order.
pub(super) fn own(account: &AccountRef) -> Result<(Iban, Option<Bic>), FieldError> {
    let iban = account.iban().cloned().ok_or_else(|| FieldError::new(Field::AccountIban, FieldProblem::Missing))?;
    Ok((iban, account.bic().cloned()))
}

/// `account` with `bic` where there is one.
fn with_bic<A>(account: A, bic: Option<Bic>, add: fn(A, Bic) -> A) -> A {
    match bic {
        Some(bic) => add(account, bic),
        None => account,
    }
}

/// How the facade writes payment documents: the DK character set, and the
/// root naming its schema (`xsi:schemaLocation`). The standard does not
/// require the location, but every example of the DFÜ agreement has it and
/// the widely used implementations send it; no bank is
/// known to refuse it, while a document without it is the less tested
/// shape.
fn write_options() -> pain001::WriteOptions {
    pain001::WriteOptions::default().with_schema_location()
}
