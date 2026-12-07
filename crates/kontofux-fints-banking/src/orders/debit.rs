//! SEPA direct debits from plain fields: the pain.008 document in a schema
//! the bank accepts, prepared for `submit` [Messages C.10.2.5, C.10.2.6,
//! C.10.3.2, C.10.3.3].
//!
//! The character policy is the one of transfers ([`Transfer`](super::Transfer)):
//! names stay as written (DK set), the purpose is converted visibly unless
//! the caller keeps it. One collection is one document: the debits of a
//! batch share the creditor (the account), the creditor identifier, the
//! date, the scheme and the sequence type ([`DebitCollection`]).

use std::fmt;

use kontofux_fints::op::{BatchDirectDebit, DebitScheme, DirectDebit as DebitOrder};
use kontofux_fints::state::{Account, SepaOrder, Service};
use kontofux_fints::types::{Amount, Bic, Date, Iban, OrderRef, SepaDescriptor};
use kontofux_fints_formats::pain008::{CreditorId, SequenceType};

use super::checks::{self, Checked, DocumentId};
use super::prepared::PreparedOrder;
use super::recipe::{AnyOrder, Inputs, Recipe, Writing};
use super::summary::{CollectionSummary, DebitMandate, OrderKind, OrderSummary, Payment};
use super::{Ready, Schemas, document};
use crate::error::{Error, Field, FieldError, FieldProblem};

/// One direct debit in plain fields: whom to collect from, how much, under
/// which mandate. Nothing is checked when the value is built.
#[derive(Clone, PartialEq, Eq)]
pub struct DirectDebit {
    pub(crate) debtor_name: String,
    pub(crate) debtor_iban: Iban,
    pub(crate) debtor_bic: Option<Bic>,
    pub(crate) amount: Amount,
    pub(crate) mandate_id: String,
    pub(crate) mandate_signed: Date,
    pub(crate) purpose: String,
    pub(crate) convert_purpose: bool,
    pub(crate) end_to_end_id: Option<String>,
}

impl DirectDebit {
    /// A collection of `amount` (in euro) from the account `iban` of `name`
    /// under the mandate `mandate_id` the debtor signed on `signed`.
    pub fn new(
        name: impl Into<String>,
        iban: Iban,
        amount: Amount,
        mandate_id: impl Into<String>,
        signed: Date,
    ) -> Self {
        Self {
            debtor_name: name.into(),
            debtor_iban: iban,
            debtor_bic: None,
            amount,
            mandate_id: mandate_id.into(),
            mandate_signed: signed,
            purpose: String::new(),
            convert_purpose: true,
            end_to_end_id: None,
        }
    }

    /// What the debtor is told, at most 140 characters as sent.
    #[must_use]
    pub fn purpose(mut self, purpose: impl Into<String>) -> Self {
        self.purpose = purpose.into();
        self
    }

    /// Sends the purpose as written instead of converting it to the basic
    /// SEPA character set (DK set, else an error).
    #[must_use]
    pub fn keep_purpose(mut self) -> Self {
        self.convert_purpose = false;
        self
    }

    /// The BIC of the debtor's bank, where the creditor's bank asks for it.
    #[must_use]
    pub fn bic(mut self, bic: Bic) -> Self {
        self.debtor_bic = Some(bic);
        self
    }

    /// An identification that travels with the debit to the debtor, at most
    /// 35 characters; unique within a batch.
    #[must_use]
    pub fn end_to_end_id(mut self, id: impl Into<String>) -> Self {
        self.end_to_end_id = Some(id.into());
        self
    }

    /// The amount.
    pub fn amount(&self) -> Amount {
        self.amount
    }
}

impl fmt::Debug for DirectDebit {
    /// Debtor, mandate and purpose are payment data: not printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DirectDebit").field("amount", &self.amount.to_string()).finish_non_exhaustive()
    }
}

/// What the debits of one submission share: the creditor identifier, the
/// collection date, the scheme and the sequence type.
///
/// By default a SEPA core direct debit (`CORE`) of a recurring series
/// (`RCUR`, which the scheme allows for a first collection too, DFÜ
/// agreement, appendix 3, 2.2.2.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebitCollection {
    pub(crate) creditor_id: String,
    pub(crate) date: Date,
    pub(crate) scheme: DebitScheme,
    pub(crate) sequence: SequenceType,
    pub(crate) creditor_name: Option<String>,
    pub(crate) reference: Option<OrderRef>,
}

impl DebitCollection {
    /// A collection on `date` by the creditor with the creditor identifier
    /// `creditor_id` ("Gläubiger-Identifikationsnummer").
    pub fn new(creditor_id: impl Into<String>, date: Date) -> Self {
        Self {
            creditor_id: creditor_id.into(),
            date,
            scheme: DebitScheme::Core,
            sequence: SequenceType::Recurring,
            creditor_name: None,
            reference: None,
        }
    }

    /// SEPA business-to-business direct debits (`B2B`) instead of core ones.
    #[must_use]
    pub fn b2b(mut self) -> Self {
        self.scheme = DebitScheme::B2b;
        self
    }

    /// The first collection of the mandates' series (`FRST`).
    #[must_use]
    pub fn first(mut self) -> Self {
        self.sequence = SequenceType::First;
        self
    }

    /// The last collection of the mandates' series (`FNAL`).
    #[must_use]
    pub fn last(mut self) -> Self {
        self.sequence = SequenceType::Final;
        self
    }

    /// Single collections under one-off mandates (`OOFF`).
    #[must_use]
    pub fn one_off(mut self) -> Self {
        self.sequence = SequenceType::OneOff;
        self
    }

    /// The creditor's name, instead of the account holder's name the bank
    /// keeps for the account. Checked like every name.
    #[must_use]
    pub fn creditor_name(mut self, name: impl Into<String>) -> Self {
        self.creditor_name = Some(name.into());
        self
    }

    /// The application's own reference for the order, never sent.
    #[must_use]
    pub fn reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The collection date.
    pub fn date(&self) -> Date {
        self.date
    }

    /// The scheme.
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The sequence type of the debits.
    pub fn sequence(&self) -> SequenceType {
        self.sequence
    }

    fn service(&self) -> Service {
        match self.scheme {
            DebitScheme::B2b => Service::DirectDebitB2b,
            _ => Service::DirectDebitCore,
        }
    }
}

/// `prepare_debit`: one debit, `HKDSE` (`HKBSE` for B2B).
pub(crate) fn debit(
    ready: &Ready<'_>,
    account: &Account,
    collection: &DebitCollection,
    debit: &DirectDebit,
) -> Result<PreparedOrder<DebitOrder>, Error> {
    let descriptor = check(ready, account, collection, 1)?;
    ready.prepare(account, descriptor, Inputs::Debit(collection.clone(), debit.clone()))
}

/// `prepare_debits`: a batch, `HKDME` (`HKBME`), at most the bank's
/// maximum of transactions.
pub(crate) fn debits(
    ready: &Ready<'_>,
    account: &Account,
    collection: &DebitCollection,
    debits: &[DirectDebit],
) -> Result<PreparedOrder<BatchDirectDebit>, Error> {
    let max = ready.state.capabilities().max_batch_transactions(collection.service());
    checks::batch_size(debits.len(), max)?;
    let descriptor = check(ready, account, collection, debits.len())?;
    ready.prepare(account, descriptor, Inputs::Debits(collection.clone(), debits.to_vec()))
}

/// What a collection needs of the access: the offer, the date (at least
/// tomorrow), the schema of `count` debits.
fn check(
    ready: &Ready<'_>,
    account: &Account,
    collection: &DebitCollection,
    count: usize,
) -> Result<SepaDescriptor, Error> {
    ready.offered(collection.service(), account)?;
    checks::execution_date(collection.date, ready.today, None)?;
    let (kind, order) = kind(collection, count);
    ready.pain008(Schemas::Offered(order), kind)
}

/// The kind of a collection of `count` debits, and the schemas it may use.
fn kind(collection: &DebitCollection, count: usize) -> (OrderKind, SepaOrder) {
    match count > 1 {
        false => (OrderKind::DirectDebit, SepaOrder::DirectDebit(collection.scheme)),
        true => (OrderKind::DebitBatch, SepaOrder::DebitBatch(collection.scheme)),
    }
}

/// The pain.008 document of `debits` under `recipe`, as the operation of a
/// batch (`as_batch`) or of a single debit.
pub(super) fn write(
    recipe: &Recipe,
    collection: &DebitCollection,
    debits: &[DirectDebit],
    as_batch: bool,
) -> Result<Writing, Error> {
    checks::batch_size(debits.len(), None)?;
    let (summary, checked) = summarise(recipe, collection, debits, as_batch)?;
    let document = document::pain008(&summary, recipe.id, recipe.schema()?)?;
    let (account, reference) = (summary.account.clone(), collection.reference.clone());
    let b2b = summary.collection.as_ref().is_some_and(|terms| terms.scheme == DebitScheme::B2b);
    let order = match as_batch {
        false => {
            let mut order = DebitOrder::new(account, document);
            if b2b {
                order = order.b2b();
            }
            AnyOrder::Debit(match reference {
                Some(reference) => order.with_reference(reference),
                None => order,
            })
        }
        true => {
            let mut order = BatchDirectDebit::new(account, document);
            if b2b {
                order = order.b2b();
            }
            AnyOrder::Debits(match reference {
                Some(reference) => order.with_reference(reference),
                None => order,
            })
        }
    };
    Ok(Writing { order, summary, conversions: checked.conversions })
}

/// What `debits` under `recipe` send, every field checked, and the
/// conversions; in a batch every debit with an end-to-end id of its own.
fn summarise(
    recipe: &Recipe,
    collection: &DebitCollection,
    debits: &[DirectDebit],
    as_batch: bool,
) -> Result<(OrderSummary, Checked), Error> {
    let mut checked = Checked::default();
    document::own(&recipe.account)?;
    let name = checked.ordering_name(Field::CreditorName, collection.creditor_name.as_deref(), &recipe.holder)?;
    CreditorId::new(&collection.creditor_id)
        .map_err(|invalid| FieldError::new(Field::CreditorId, FieldProblem::Invalid(invalid)))?;
    let mut payments = Vec::with_capacity(debits.len());
    for (index, debit) in debits.iter().enumerate() {
        checked.transaction = (debits.len() > 1).then_some(index);
        let generate = as_batch.then_some((recipe.id, index));
        let payment = payment(&mut checked, debit, generate, &payments)?;
        payments.push(payment);
    }
    checked.transaction = None;
    let (kind, _) = kind(collection, debits.len());
    let mut summary = OrderSummary::new(kind, recipe, name, payments);
    summary.collection = Some(CollectionSummary {
        creditor_id: collection.creditor_id.clone(),
        date: collection.date,
        scheme: collection.scheme,
        sequence: collection.sequence,
    });
    Ok((summary, checked))
}

/// One debit as it will be sent; `generate` in a batch.
fn payment(
    checked: &mut Checked,
    debit: &DirectDebit,
    generate: Option<(DocumentId, usize)>,
    earlier: &[Payment],
) -> Result<Payment, FieldError> {
    let name = checked.name(Field::DebtorName, &debit.debtor_name)?;
    checked.euro(debit.amount)?;
    checked.identification(Field::MandateId, &debit.mandate_id)?;
    let purpose = checked.purpose(&debit.purpose, !debit.convert_purpose)?;
    let end_to_end_id = checked.end_to_end_id(debit.end_to_end_id.as_deref(), generate, earlier)?;
    Ok(Payment {
        name,
        iban: debit.debtor_iban.clone(),
        bic: debit.debtor_bic.clone(),
        amount: debit.amount,
        purpose,
        end_to_end_id,
        mandate: Some(DebitMandate { id: debit.mandate_id.clone(), signed: debit.mandate_signed }),
    })
}
