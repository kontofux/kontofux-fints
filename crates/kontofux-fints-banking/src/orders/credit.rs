//! Credit transfers from plain fields: single, instant, scheduled, batch,
//! standing orders and the changes of held ones, each written as a pain.001
//! document in a schema the bank accepts and prepared for `submit`.
//!
//! Each kind has two halves: `prepare_*` checks what needs the access
//! (offer, permission, lead days, the bank's batch size, the schema) and
//! makes the [`Recipe`]; `write_*` writes the recipe without the access, at
//! preparation and again when a prepared order is read back.

use kontofux_fints::error::NotOffered;
use kontofux_fints::op::{
    BatchTransfer, CreateStandingOrder, CreditTransfer, InternalTransfer, ModifyScheduledTransfer, ModifyStandingOrder,
    PendingTransfer, ScheduledTransfer, SepaDocument, StandingOrder, StandingOrderSchedule,
};
use kontofux_fints::state::{Account, SepaOrder, Service};
use kontofux_fints::types::{Date, OrderId, SegmentId};

use super::checks::{self, Checked, DocumentId};
use super::held::Effective;
use super::prepared::PreparedOrder;
use super::recipe::{AnyOrder, Inputs, Recipe, Writing};
use super::summary::{OrderKind, OrderSummary, Payment};
use super::transfer::{BatchOptions, Speed, Transfer};
use super::{Ready, Schemas, document, holder_of};
use crate::error::{Error, Field, FieldError, FieldProblem};

/// `prepare_transfer`.
pub(crate) fn transfer(
    ready: &Ready<'_>,
    account: &Account,
    transfer: &Transfer,
    speed: Speed,
) -> Result<PreparedOrder<CreditTransfer>, Error> {
    let (kind, service, sepa) = match speed {
        Speed::Standard => (OrderKind::Transfer, Service::Transfer, SepaOrder::Transfer),
        Speed::Instant => (OrderKind::InstantTransfer, Service::InstantTransfer, SepaOrder::InstantTransfer),
    };
    ready.offered(service, account)?;
    let descriptor = ready.pain001(Schemas::Offered(sepa), kind)?;
    ready.prepare(account, descriptor, Inputs::Transfer(transfer.clone(), speed))
}

/// `prepare_internal_transfer`: that the bank lists the payee is checked
/// with the submission, in the bank's list of that time.
pub(crate) fn internal(
    ready: &Ready<'_>,
    account: &Account,
    transfer: &Transfer,
) -> Result<PreparedOrder<InternalTransfer>, Error> {
    ready.offered(Service::InternalTransfer, account)?;
    let descriptor = ready.pain001(Schemas::Offered(SepaOrder::InternalTransfer), OrderKind::InternalTransfer)?;
    ready.prepare(account, descriptor, Inputs::Internal(transfer.clone()))
}

/// `prepare_scheduled_transfer`: the date within the bank's lead days.
pub(crate) fn scheduled(
    ready: &Ready<'_>,
    account: &Account,
    transfer: &Transfer,
    date: Date,
) -> Result<PreparedOrder<ScheduledTransfer>, Error> {
    ready.offered(Service::ScheduledTransfer, account)?;
    checks::execution_date(date, ready.today, ready.state.capabilities().lead_days(Service::ScheduledTransfer))?;
    let descriptor = ready.pain001(Schemas::Offered(SepaOrder::Transfer), OrderKind::ScheduledTransfer)?;
    ready.prepare(account, descriptor, Inputs::Scheduled(transfer.clone(), date))
}

/// `prepare_change_scheduled`: the whole new transfer with its date, in
/// the schema the bank listed the transfer in (the bank's best one for a
/// transfer known only by its id) [Messages C.10.2.2.2].
pub(crate) fn change_scheduled(
    ready: &Ready<'_>,
    pending: &PendingTransfer,
    transfer: &Transfer,
    date: Date,
) -> Result<PreparedOrder<ModifyScheduledTransfer>, Error> {
    ready.capacity()?;
    checks::execution_date(date, ready.today, ready.state.capabilities().lead_days(Service::ScheduledTransfer))?;
    let order_id = held_id(pending.order_id(), "HKCSA")?;
    let schemas = pending.document().map_or(Schemas::Offered(SepaOrder::Transfer), Schemas::Listed);
    let descriptor = ready.pain001(schemas, OrderKind::ChangeScheduledTransfer)?;
    let inputs = Inputs::ChangeScheduled { order_id, transfer: transfer.clone(), date };
    ready.prepare_for(pending.account(), &holder_of(ready.state, pending.account()), Some(descriptor), inputs)
}

/// `prepare_batch`: one document, one debtor, at most the bank's maximum
/// of transactions.
pub(crate) fn batch(
    ready: &Ready<'_>,
    account: &Account,
    transfers: &[Transfer],
    options: &BatchOptions,
) -> Result<PreparedOrder<BatchTransfer>, Error> {
    let (kind, service, sepa) = match options.speed {
        Speed::Standard => (OrderKind::BatchTransfer, Service::BatchTransfer, SepaOrder::Transfer),
        Speed::Instant => (OrderKind::InstantBatchTransfer, Service::InstantBatchTransfer, SepaOrder::InstantBatch),
    };
    ready.offered(service, account)?;
    checks::batch_size(transfers.len(), ready.state.capabilities().max_batch_transactions(service))?;
    let descriptor = ready.pain001(Schemas::Offered(sepa), kind)?;
    ready.prepare(account, descriptor, Inputs::Batch(transfers.to_vec(), options.clone()))
}

/// `prepare_standing_order`: the first execution within the bank's lead
/// days; the document has no execution date of its own.
pub(crate) fn standing_order(
    ready: &Ready<'_>,
    account: &Account,
    transfer: &Transfer,
    schedule: StandingOrderSchedule,
) -> Result<PreparedOrder<CreateStandingOrder>, Error> {
    ready.offered(Service::StandingOrders, account)?;
    first_execution(ready, &schedule)?;
    let descriptor = ready.pain001(Schemas::Offered(SepaOrder::Transfer), OrderKind::StandingOrder)?;
    ready.prepare(account, descriptor, Inputs::Standing(transfer.clone(), schedule))
}

/// `prepare_change_standing_order`: payment and schedule replaced, in the
/// schema of the listed order (the bank's best one for an order known only
/// by its id), from the next execution or from a date within the bank's
/// lead days for changes [Messages C.10.2.3.2].
pub(crate) fn change_standing_order(
    ready: &Ready<'_>,
    standing: &StandingOrder,
    transfer: &Transfer,
    schedule: StandingOrderSchedule,
    effective: Effective,
) -> Result<PreparedOrder<ModifyStandingOrder>, Error> {
    ready.capacity()?;
    first_execution(ready, &schedule)?;
    let changes = ready.state.capabilities().standing_order_changes();
    let effective = effective.checked(ready.today, changes.map(|rules| rules.min_lead_days..=rules.max_lead_days))?;
    let order_id = held_id(standing.order_id(), "HKCDN")?;
    let schemas = standing.document().map_or(Schemas::Offered(SepaOrder::Transfer), Schemas::Listed);
    let descriptor = ready.pain001(schemas, OrderKind::ChangeStandingOrder)?;
    let held = standing.schedule().clone();
    let inputs = Inputs::ChangeStanding { order_id, held, transfer: transfer.clone(), schedule, effective };
    ready.prepare_for(standing.account(), &holder_of(ready.state, standing.account()), Some(descriptor), inputs)
}

/// The id a change names; a held order the bank listed without one cannot
/// be changed by FinTS [Messages C.10.2.2.2, C.10.2.3.2].
pub(super) fn held_id(order_id: Option<&OrderId>, segment: &'static str) -> Result<OrderId, Error> {
    let what = "changing an order the bank listed without an order id";
    order_id
        .cloned()
        .ok_or(Error::NotOffered(NotOffered::NotAllowed { segment: SegmentId::from_static(segment), what }))
}

/// The first execution of a standing order, checked against the bank's
/// lead days where it is a calendar date.
fn first_execution(ready: &Ready<'_>, schedule: &StandingOrderSchedule) -> Result<(), Error> {
    match schedule.first().to_date() {
        Some(first) => {
            checks::execution_date(first, ready.today, ready.state.capabilities().lead_days(Service::StandingOrders))
        }
        None => Ok(()),
    }
}

/// A single transfer, standard or instant.
pub(super) fn write_transfer(recipe: &Recipe, transfer: &Transfer, speed: Speed) -> Result<Writing, Error> {
    let kind = match speed {
        Speed::Standard => OrderKind::Transfer,
        Speed::Instant => OrderKind::InstantTransfer,
    };
    let (summary, checked) = summarise(recipe, kind, &[transfer], transfer.ordering_name.as_deref())?;
    written(recipe, summary, checked, |summary, document| {
        let mut op = CreditTransfer::new(summary.account.clone(), document);
        if summary.instant() {
            op = op.instant();
        }
        AnyOrder::Credit(match &transfer.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// A transfer to one of the bank's recipient accounts, never the debited
/// account itself.
pub(super) fn write_internal(recipe: &Recipe, transfer: &Transfer) -> Result<Writing, Error> {
    if recipe.account.iban() == Some(&transfer.payee_iban) {
        return Err(FieldError::new(Field::PayeeIban, FieldProblem::NotAllowed).into());
    }
    let name = transfer.ordering_name.as_deref();
    let (summary, checked) = summarise(recipe, OrderKind::InternalTransfer, &[transfer], name)?;
    written(recipe, summary, checked, |summary, document| {
        let op = InternalTransfer::new(summary.account.clone(), document);
        AnyOrder::Internal(match &transfer.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// A transfer on `date`.
pub(super) fn write_scheduled(recipe: &Recipe, transfer: &Transfer, date: Date) -> Result<Writing, Error> {
    let name = transfer.ordering_name.as_deref();
    let (mut summary, checked) = summarise(recipe, OrderKind::ScheduledTransfer, &[transfer], name)?;
    summary.execution = Some(date);
    written(recipe, summary, checked, |summary, document| {
        let op = ScheduledTransfer::new(summary.account.clone(), document);
        AnyOrder::Scheduled(match &transfer.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// The change of the held transfer `order_id`.
pub(super) fn write_change_scheduled(
    recipe: &Recipe,
    order_id: &OrderId,
    transfer: &Transfer,
    date: Date,
) -> Result<Writing, Error> {
    let (kind, name) = (OrderKind::ChangeScheduledTransfer, transfer.ordering_name.as_deref());
    let (mut summary, checked) = summarise(recipe, kind, &[transfer], name)?;
    summary.execution = Some(date);
    summary.held_order = Some(order_id.clone());
    written(recipe, summary, checked, |summary, document| {
        let held = PendingTransfer::from_order_id(summary.account.clone(), order_id.clone());
        let op = ModifyScheduledTransfer::new(&held, document);
        AnyOrder::ChangeScheduled(match &transfer.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// A batch: every transaction with an end-to-end id of its own, given or
/// generated.
pub(super) fn write_batch(recipe: &Recipe, transfers: &[Transfer], options: &BatchOptions) -> Result<Writing, Error> {
    let kind = match options.speed {
        Speed::Standard => OrderKind::BatchTransfer,
        Speed::Instant => OrderKind::InstantBatchTransfer,
    };
    checks::batch_size(transfers.len(), None)?;
    let all: Vec<&Transfer> = transfers.iter().collect();
    let (mut summary, checked) = summarise(recipe, kind, &all, options.ordering_name.as_deref())?;
    summary.single_bookings = options.single_bookings;
    summary.without_payee_verification = options.without_payee_verification;
    written(recipe, summary, checked, |summary, document| {
        let mut op = BatchTransfer::new(summary.account.clone(), document);
        if summary.instant() {
            op = op.instant();
        }
        if summary.single_bookings {
            op = op.single_bookings();
        }
        if summary.without_payee_verification {
            op = op.without_payee_verification();
        }
        AnyOrder::Batch(match &options.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// A new standing order: the schedule goes into the order, not the
/// document, which has no execution date of its own.
pub(super) fn write_standing(
    recipe: &Recipe,
    transfer: &Transfer,
    schedule: &StandingOrderSchedule,
) -> Result<Writing, Error> {
    let name = transfer.ordering_name.as_deref();
    let (mut summary, checked) = summarise(recipe, OrderKind::StandingOrder, &[transfer], name)?;
    summary.schedule = Some(schedule.clone());
    written(recipe, summary, checked, |summary, document| {
        let op = CreateStandingOrder::new(summary.account.clone(), document, schedule.clone());
        AnyOrder::Standing(match &transfer.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// The change of the held standing order `order_id`, whose schedule is
/// `held`, from the next execution or from `effective`.
pub(super) fn write_change_standing(
    recipe: &Recipe,
    order_id: &OrderId,
    (held, effective): (&StandingOrderSchedule, Option<Date>),
    transfer: &Transfer,
    schedule: &StandingOrderSchedule,
) -> Result<Writing, Error> {
    let name = transfer.ordering_name.as_deref();
    let (mut summary, checked) = summarise(recipe, OrderKind::ChangeStandingOrder, &[transfer], name)?;
    summary.schedule = Some(schedule.clone());
    summary.held_order = Some(order_id.clone());
    summary.effective = effective;
    written(recipe, summary, checked, |summary, document| {
        let held = StandingOrder::from_order_id(summary.account.clone(), order_id.clone(), held.clone());
        let mut op = ModifyStandingOrder::new(&held, document, schedule.clone());
        if let Some(date) = effective {
            op = op.effective(date);
        }
        AnyOrder::ChangeStanding(match &transfer.reference {
            Some(reference) => op.with_reference(reference.clone()),
            None => op,
        })
    })
}

/// Writes the document of `summary` and makes the operation of it with
/// `operation`.
fn written(
    recipe: &Recipe,
    summary: OrderSummary,
    checked: Checked,
    operation: impl FnOnce(&OrderSummary, SepaDocument) -> AnyOrder,
) -> Result<Writing, Error> {
    let document = document::pain001(&summary, recipe.id, recipe.schema()?)?;
    let order = operation(&summary, document);
    Ok(Writing { order, summary, conversions: checked.conversions })
}

/// What `transfers` under `recipe` send, every field checked, and the
/// conversions; nothing of the order beyond its transactions yet.
fn summarise(
    recipe: &Recipe,
    kind: OrderKind,
    transfers: &[&Transfer],
    ordering_name: Option<&str>,
) -> Result<(OrderSummary, Checked), Error> {
    let mut checked = Checked::default();
    document::own(&recipe.account)?;
    let ordering_name = checked.ordering_name(Field::OrderingName, ordering_name, &recipe.holder)?;
    let mut payments = Vec::with_capacity(transfers.len());
    for (index, transfer) in transfers.iter().enumerate() {
        checked.transaction = (transfers.len() > 1).then_some(index);
        let generate = kind.is_batch().then_some((recipe.id, index));
        let payment = payment(&mut checked, kind, transfer, generate, &payments)?;
        payments.push(payment);
    }
    checked.transaction = None;
    Ok((OrderSummary::new(kind, recipe, ordering_name, payments), checked))
}

/// One transfer as it will be sent; `generate` in a batch (the document
/// and the transfer's position), whose transfers have no ordering name of
/// their own.
fn payment(
    checked: &mut Checked,
    kind: OrderKind,
    transfer: &Transfer,
    generate: Option<(DocumentId, usize)>,
    earlier: &[Payment],
) -> Result<Payment, FieldError> {
    if generate.is_some() && transfer.ordering_name.is_some() {
        return Err(FieldError::new(Field::OrderingName, FieldProblem::NotAllowed)
            .in_transaction(checked.transaction.unwrap_or_default()));
    }
    // The payee's name of an internal transfer comes from the bank's list.
    let name = match kind {
        OrderKind::InternalTransfer => checked.bank_name(Field::PayeeName, &transfer.payee_name)?,
        _ => checked.name(Field::PayeeName, &transfer.payee_name)?,
    };
    checked.euro(transfer.amount)?;
    let purpose = checked.purpose(&transfer.purpose, !transfer.convert_purpose)?;
    let end_to_end_id = checked.end_to_end_id(transfer.end_to_end_id.as_deref(), generate, earlier)?;
    Ok(Payment {
        name,
        iban: transfer.payee_iban.clone(),
        bic: transfer.payee_bic.clone(),
        amount: transfer.amount,
        purpose,
        end_to_end_id,
        mandate: None,
    })
}
