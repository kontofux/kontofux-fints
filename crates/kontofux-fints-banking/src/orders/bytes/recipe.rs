//! The fields of a [`Recipe`]: what [`super`]'s envelope carries.
//!
//! Every value is written in the text form its type reads back (`Date`,
//! `Decimal`, `Iban`, … as ISO text), so that reading it runs the type's own
//! validation; numbers are decimal text, flags empty fields.

use kontofux_fints::op::ScheduleUnit;
use kontofux_fints::op::{DebitScheme, StandingOrderSchedule};
use kontofux_fints::setup::AccessId;
use kontofux_fints::state::StateError;
use kontofux_fints::types::{
    AccountRef, Amount, BankCode, Bic, Currency, Date, Decimal, Iban, OrderId, OrderRef, SepaDescriptor, Timestamp,
    VirtualDate,
};
use kontofux_fints_formats::pain008::SequenceType;

use super::{Reader, Writer, exemption, held, open, returned, seal, trusted};
use crate::orders::prepared::Binding;
use crate::orders::recipe::{Inputs, Recipe};
use crate::orders::transfer::{BatchOptions, Speed, Transfer};
use crate::orders::{DebitCollection, DirectDebit};

/// The recipe in its persistent form.
pub(in crate::orders) fn encode(recipe: &Recipe) -> Vec<u8> {
    let mut out = Writer::new();
    out.bytes(1, &recipe.binding.access.to_bytes())
        .optional(2, recipe.binding.bank.map(|version| version.to_string()).as_deref())
        .optional(3, recipe.binding.user.map(|version| version.to_string()).as_deref())
        .text(4, &recipe.id.0.to_string())
        .bytes(5, &recipe.id.1)
        .nested(6, |out| account(out, &recipe.account))
        .text(7, &recipe.holder)
        .optional(8, recipe.descriptor.as_ref().map(SepaDescriptor::as_str))
        .nested(9, |out| inputs(out, &recipe.inputs));
    seal(&out.finish())
}

/// The recipe `bytes` hold, every field read with its type's checks.
///
/// # Errors
///
/// What [`open`] refuses; [`StateError::Corrupt`] for a field that is
/// missing, unknown, repeated or not a valid value.
pub(in crate::orders) fn decode(bytes: &[u8]) -> Result<Recipe, StateError> {
    let fields = Reader::read(open(bytes)?, &[1, 2, 3, 4, 5, 6, 7, 8, 9], &[])?;
    let access = AccessId::from_bytes(fields.required(1)?).map_err(|_| StateError::Corrupt)?;
    let binding = Binding { access, bank: optional(&fields, 2, number)?, user: optional(&fields, 3, number)? };
    let time = valid(Timestamp::parse(fields.required_text(4)?))?;
    let nonce: [u8; 8] = fields.required(5)?.try_into().map_err(|_| StateError::Corrupt)?;
    let account = read_account(fields.required(6)?)?;
    Ok(Recipe {
        binding,
        id: (time, nonce),
        holder: fields.required_text(7)?.to_owned(),
        descriptor: optional(&fields, 8, |text| valid(SepaDescriptor::new(text)))?,
        inputs: read_inputs(fields.required(9)?, &account)?,
        account,
    })
}

// Inputs: 1 kind (`transfer`, `internal`, `scheduled`, `change-scheduled`, `batch`,
// `standing`, `change-standing`, `debit`, `debits`, `delete-scheduled`,
// `delete-standing`, `suspend-standing`, `return-debit`, `add-trusted`,
// `change-trusted`, `remove-trusted`, `create-exemption`,
// `change-exemption`, `delete-exemption`), 2 transfer (repeated), 3 instant,
// 4 date, 5 order id, 6 the held order's schedule, 7 schedule, 8 batch
// options, 9 collection, 10 debit (repeated), 11 effective date,
// 12 reference, 13 suspension, 14 the held order's document, 15 its
// execution time, 16 the details of a kind with a layout of its own
// (`return-debit`, `add-trusted`, `change-trusted`, `remove-trusted`,
// `create-exemption`, `change-exemption`, `delete-exemption`).

fn inputs(out: &mut Writer, inputs: &Inputs) {
    match inputs {
        Inputs::Transfer(transfer, speed) => {
            out.text(1, "transfer").nested(2, |out| write_transfer(out, transfer)).flag(3, *speed == Speed::Instant);
        }
        Inputs::Internal(transfer) => {
            out.text(1, "internal").nested(2, |out| write_transfer(out, transfer));
        }
        Inputs::Scheduled(transfer, date) => {
            out.text(1, "scheduled").nested(2, |out| write_transfer(out, transfer)).text(4, &date.to_string());
        }
        Inputs::ChangeScheduled { order_id, transfer, date } => {
            out.text(1, "change-scheduled").nested(2, |out| write_transfer(out, transfer));
            out.text(4, &date.to_string()).text(5, order_id.as_str());
        }
        Inputs::Batch(transfers, options) => {
            out.text(1, "batch");
            for transfer in transfers {
                out.nested(2, |out| write_transfer(out, transfer));
            }
            out.nested(8, |out| batch_options(out, options));
        }
        Inputs::Standing(transfer, schedule) => {
            out.text(1, "standing").nested(2, |out| write_transfer(out, transfer));
            out.nested(7, |out| write_schedule(out, schedule));
        }
        Inputs::ChangeStanding { order_id, held, transfer, schedule, effective } => {
            out.text(1, "change-standing").nested(2, |out| write_transfer(out, transfer)).text(5, order_id.as_str());
            out.nested(6, |out| write_schedule(out, held)).nested(7, |out| write_schedule(out, schedule));
            out.optional(11, effective.map(|date| date.to_string()).as_deref());
        }
        Inputs::Debit(collection, debit) => {
            out.text(1, "debit").nested(9, |out| write_collection(out, collection));
            out.nested(10, |out| write_debit(out, debit));
        }
        Inputs::Debits(collection, debits) => {
            out.text(1, "debits").nested(9, |out| write_collection(out, collection));
            for debit in debits {
                out.nested(10, |out| write_debit(out, debit));
            }
        }
        Inputs::DeleteScheduled { .. } | Inputs::DeleteStanding { .. } | Inputs::SuspendStanding { .. } => {
            held::write_inputs(out, inputs);
        }
        Inputs::ReturnDebit { .. } => returned::write_inputs(out, inputs),
        Inputs::Trusted { .. } => trusted::write_inputs(out, inputs),
        Inputs::Exemption { .. } => exemption::write_inputs(out, inputs),
    }
}

fn read_inputs(bytes: &[u8], account: &AccountRef) -> Result<Inputs, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], &[2, 10])?;
    let kind = fields.required_text(1)?;
    if kind == "return-debit" {
        return returned::read_inputs(&fields, account);
    }
    if matches!(kind, trusted::ADD | trusted::CHANGE | trusted::REMOVE) {
        return trusted::read_inputs(kind, &fields);
    }
    if matches!(kind, exemption::CREATE | exemption::CHANGE | exemption::DELETE) {
        return exemption::read_inputs(kind, &fields);
    }
    if fields.bytes(16).is_some() {
        return Err(StateError::Corrupt);
    }
    if matches!(kind, "batch" | "debits") {
        return read_batch(kind, &fields);
    }
    if matches!(kind, "delete-scheduled" | "delete-standing" | "suspend-standing") {
        return held::read_inputs(kind, &fields);
    }
    if [12, 13, 14, 15].iter().any(|tag| fields.bytes(*tag).is_some()) {
        return Err(StateError::Corrupt);
    }
    let transfers = fields.all(2).map(read_transfer).collect::<Result<Vec<_>, _>>()?;
    let debits = fields.all(10).map(read_debit).collect::<Result<Vec<_>, _>>()?;
    let date = || valid(Date::parse(fields.required_text(4)?));
    let order_id = || valid(OrderId::new(fields.required_text(5)?));
    let schedule = |tag| read_schedule(fields.required(tag)?);
    let collection = || read_collection(fields.required(9)?);
    let unused = |tags: &[u8]| tags.iter().all(|tag| fields.bytes(*tag).is_none());
    let inputs = match (kind, one(transfers), one(debits)) {
        ("transfer", Some(transfer), _) if unused(&[4, 5, 6, 7, 8, 9, 10, 11]) => {
            let speed = if fields.flag(3)? { Speed::Instant } else { Speed::Standard };
            Inputs::Transfer(transfer, speed)
        }
        ("internal", Some(transfer), _) if unused(&[3, 4, 5, 6, 7, 8, 9, 10, 11]) => Inputs::Internal(transfer),
        ("scheduled", Some(transfer), _) if unused(&[3, 5, 6, 7, 8, 9, 10, 11]) => Inputs::Scheduled(transfer, date()?),
        ("change-scheduled", Some(transfer), _) if unused(&[3, 6, 7, 8, 9, 10, 11]) => {
            Inputs::ChangeScheduled { order_id: order_id()?, transfer, date: date()? }
        }
        ("standing", Some(transfer), _) if unused(&[3, 4, 5, 6, 8, 9, 10, 11]) => {
            Inputs::Standing(transfer, schedule(7)?)
        }
        ("change-standing", Some(transfer), _) if unused(&[3, 4, 8, 9, 10]) => Inputs::ChangeStanding {
            order_id: order_id()?,
            held: schedule(6)?,
            transfer,
            schedule: schedule(7)?,
            effective: optional(&fields, 11, |text| valid(Date::parse(text)))?,
        },
        ("debit", _, Some(debit)) if unused(&[2, 3, 4, 5, 6, 7, 8, 11]) => Inputs::Debit(collection()?, debit),
        _ => return Err(StateError::Corrupt),
    };
    Ok(inputs)
}

/// The inputs of a batch of transfers or debits.
fn read_batch(kind: &str, fields: &Reader<'_>) -> Result<Inputs, StateError> {
    let unused = |tags: &[u8]| tags.iter().all(|tag| fields.bytes(*tag).is_none());
    match kind {
        "batch" if unused(&[3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15]) => {
            let transfers = fields.all(2).map(read_transfer).collect::<Result<Vec<_>, _>>()?;
            Ok(Inputs::Batch(transfers, read_batch_options(fields.required(8)?)?))
        }
        "debits" if unused(&[2, 3, 4, 5, 6, 7, 8, 11, 12, 13, 14, 15]) => {
            let debits = fields.all(10).map(read_debit).collect::<Result<Vec<_>, _>>()?;
            Ok(Inputs::Debits(read_collection(fields.required(9)?)?, debits))
        }
        _ => Err(StateError::Corrupt),
    }
}

/// The only element of `values`, if there is exactly one.
fn one<T>(values: Vec<T>) -> Option<T> {
    let mut values = values.into_iter();
    let first = values.next()?;
    values.next().is_none().then_some(first)
}

// Transfer: 1 name, 2 IBAN, 3 BIC, 4 amount, 5 currency, 6 purpose,
// 7 purpose kept, 8 end-to-end id, 9 ordering name, 10 reference.
fn write_transfer(out: &mut Writer, transfer: &Transfer) {
    out.text(1, &transfer.payee_name)
        .text(2, transfer.payee_iban.as_str())
        .optional(3, transfer.payee_bic.as_ref().map(Bic::as_str))
        .text(4, &transfer.amount.value.to_string())
        .text(5, transfer.amount.currency.as_str())
        .text(6, &transfer.purpose)
        .flag(7, !transfer.convert_purpose)
        .optional(8, transfer.end_to_end_id.as_deref())
        .optional(9, transfer.ordering_name.as_deref())
        .optional(10, transfer.reference.as_ref().map(OrderRef::as_str));
}

fn read_transfer(bytes: &[u8]) -> Result<Transfer, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[])?;
    Ok(Transfer {
        payee_name: fields.required_text(1)?.to_owned(),
        payee_iban: valid(Iban::parse(fields.required_text(2)?))?,
        payee_bic: optional(&fields, 3, |text| valid(Bic::parse(text)))?,
        amount: amount(&fields, 4, 5)?,
        purpose: fields.required_text(6)?.to_owned(),
        convert_purpose: !fields.flag(7)?,
        end_to_end_id: fields.text(8)?.map(str::to_owned),
        ordering_name: fields.text(9)?.map(str::to_owned),
        reference: optional(&fields, 10, |text| valid(OrderRef::new(text)))?,
    })
}

// Direct debit: 1 name, 2 IBAN, 3 BIC, 4 amount, 5 currency, 6 mandate,
// 7 date signed, 8 purpose, 9 purpose kept, 10 end-to-end id.
fn write_debit(out: &mut Writer, debit: &DirectDebit) {
    out.text(1, &debit.debtor_name)
        .text(2, debit.debtor_iban.as_str())
        .optional(3, debit.debtor_bic.as_ref().map(Bic::as_str))
        .text(4, &debit.amount.value.to_string())
        .text(5, debit.amount.currency.as_str())
        .text(6, &debit.mandate_id)
        .text(7, &debit.mandate_signed.to_string())
        .text(8, &debit.purpose)
        .flag(9, !debit.convert_purpose)
        .optional(10, debit.end_to_end_id.as_deref());
}

fn read_debit(bytes: &[u8]) -> Result<DirectDebit, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[])?;
    Ok(DirectDebit {
        debtor_name: fields.required_text(1)?.to_owned(),
        debtor_iban: valid(Iban::parse(fields.required_text(2)?))?,
        debtor_bic: optional(&fields, 3, |text| valid(Bic::parse(text)))?,
        amount: amount(&fields, 4, 5)?,
        mandate_id: fields.required_text(6)?.to_owned(),
        mandate_signed: valid(Date::parse(fields.required_text(7)?))?,
        purpose: fields.required_text(8)?.to_owned(),
        convert_purpose: !fields.flag(9)?,
        end_to_end_id: fields.text(10)?.map(str::to_owned),
    })
}

// Collection: 1 creditor id, 2 date, 3 B2B, 4 sequence, 5 creditor name,
// 6 reference.
const SEQUENCES: [(SequenceType, &str); 4] = [
    (SequenceType::First, "FRST"),
    (SequenceType::Recurring, "RCUR"),
    (SequenceType::Final, "FNAL"),
    (SequenceType::OneOff, "OOFF"),
];

fn write_collection(out: &mut Writer, collection: &DebitCollection) {
    let sequence = SEQUENCES.iter().find(|(sequence, _)| *sequence == collection.sequence).map(|(_, code)| *code);
    out.text(1, &collection.creditor_id)
        .text(2, &collection.date.to_string())
        .flag(3, collection.scheme == DebitScheme::B2b)
        .text(4, sequence.unwrap_or_default())
        .optional(5, collection.creditor_name.as_deref())
        .optional(6, collection.reference.as_ref().map(OrderRef::as_str));
}

fn read_collection(bytes: &[u8]) -> Result<DebitCollection, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6], &[])?;
    let code = fields.required_text(4)?;
    let sequence = SEQUENCES.iter().find(|(_, known)| *known == code).map(|(sequence, _)| *sequence);
    Ok(DebitCollection {
        creditor_id: fields.required_text(1)?.to_owned(),
        date: valid(Date::parse(fields.required_text(2)?))?,
        scheme: if fields.flag(3)? { DebitScheme::B2b } else { DebitScheme::Core },
        sequence: sequence.ok_or(StateError::Corrupt)?,
        creditor_name: fields.text(5)?.map(str::to_owned),
        reference: optional(&fields, 6, |text| valid(OrderRef::new(text)))?,
    })
}

// Batch options: 1 instant, 2 single bookings, 3 without payee
// verification, 4 ordering name, 5 reference.
fn batch_options(out: &mut Writer, options: &BatchOptions) {
    out.flag(1, options.speed == Speed::Instant)
        .flag(2, options.single_bookings)
        .flag(3, options.without_payee_verification)
        .optional(4, options.ordering_name.as_deref())
        .optional(5, options.reference.as_ref().map(OrderRef::as_str));
}

fn read_batch_options(bytes: &[u8]) -> Result<BatchOptions, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5], &[])?;
    Ok(BatchOptions {
        speed: if fields.flag(1)? { Speed::Instant } else { Speed::Standard },
        single_bookings: fields.flag(2)?,
        without_payee_verification: fields.flag(3)?,
        ordering_name: fields.text(4)?.map(str::to_owned),
        reference: optional(&fields, 5, |text| valid(OrderRef::new(text)))?,
    })
}

// Schedule: 1 first, 2 weekly, 3 rhythm, 4 day, 5 last; dates as
// `YYYY-MM-DD`, which a virtual date ("30 February") may be.
pub(super) fn write_schedule(out: &mut Writer, schedule: &StandingOrderSchedule) {
    out.text(1, &virtual_date(schedule.first()))
        .flag(2, schedule.unit() == ScheduleUnit::Weekly)
        .text(3, &schedule.every().to_string())
        .text(4, &schedule.day().to_string())
        .optional(5, schedule.last().map(virtual_date).as_deref());
}

pub(super) fn read_schedule(bytes: &[u8]) -> Result<StandingOrderSchedule, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5], &[])?;
    let first = read_virtual_date(fields.required_text(1)?)?;
    let (every, day) = (number(fields.required_text(3)?)?, number(fields.required_text(4)?)?);
    let schedule = match fields.flag(2)? {
        true => StandingOrderSchedule::weekly(first, every, day),
        false => StandingOrderSchedule::monthly(first, every, day),
    };
    let schedule = valid(schedule)?;
    Ok(match optional(&fields, 5, read_virtual_date)? {
        Some(last) => schedule.until(last),
        None => schedule,
    })
}

fn virtual_date(date: VirtualDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

fn read_virtual_date(text: &str) -> Result<VirtualDate, StateError> {
    let mut parts = text.splitn(3, '-');
    let mut next = || parts.next().ok_or(StateError::Corrupt);
    let (year, month, day) = (number(next()?)?, number(next()?)?, number(next()?)?);
    valid(VirtualDate::new(year, month, day))
}

// Account: 1 IBAN, 2 BIC, 3 number, 4 subaccount, 5 bank country, 6 bank
// code. An order's account has an IBAN: a SEPA order without one is never
// prepared.
fn account(out: &mut Writer, account: &AccountRef) {
    out.optional(1, account.iban().map(Iban::as_str))
        .optional(2, account.bic().map(Bic::as_str))
        .optional(3, account.number())
        .optional(4, account.subaccount())
        .optional(5, account.bank().map(|bank| bank.country().to_string()).as_deref())
        .optional(6, account.bank().map(BankCode::code));
}

fn read_account(bytes: &[u8]) -> Result<AccountRef, StateError> {
    let fields = Reader::read(bytes, &[1, 2, 3, 4, 5, 6], &[])?;
    let iban = valid(Iban::parse(fields.required_text(1)?))?;
    let account = AccountRef::sepa(iban, optional(&fields, 2, |text| valid(Bic::parse(text)))?);
    let Some(account_number) = fields.text(3)? else {
        let national = [4, 5, 6].iter().any(|tag| fields.bytes(*tag).is_some());
        return if national { Err(StateError::Corrupt) } else { Ok(account) };
    };
    let bank = valid(BankCode::new(number(fields.required_text(5)?)?, fields.required_text(6)?))?;
    valid(account.with_national(account_number, fields.text(4)?, bank))
}

/// The amount under the tags of its value and its currency.
pub(super) fn amount(fields: &Reader<'_>, value: u8, currency: u8) -> Result<Amount, StateError> {
    let value = valid(Decimal::parse(fields.required_text(value)?))?;
    Ok(Amount::new(value, valid(Currency::new(fields.required_text(currency)?))?))
}

/// The value under `tag`, read by `read`, if there is one.
pub(super) fn optional<'a, T>(
    fields: &Reader<'a>,
    tag: u8,
    read: impl FnOnce(&'a str) -> Result<T, StateError>,
) -> Result<Option<T>, StateError> {
    fields.text(tag)?.map(read).transpose()
}

/// A decimal number of the size `T` holds.
pub(super) fn number<T: std::str::FromStr>(text: &str) -> Result<T, StateError> {
    match text.bytes().all(|byte| byte.is_ascii_digit()) {
        true => text.parse().map_err(|_| StateError::Corrupt),
        false => Err(StateError::Corrupt),
    }
}

/// A value its type accepted; any refusal is a corrupt recipe.
pub(super) fn valid<T, E>(value: Result<T, E>) -> Result<T, StateError> {
    value.map_err(|_| StateError::Corrupt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_plain_decimal_digits() {
        assert_eq!(number::<u8>("12").unwrap(), 12);
        assert!(number::<u8>("+1").is_err() && number::<u8>("").is_err() && number::<u8>("256").is_err());
    }

    #[test]
    fn a_virtual_date_keeps_a_day_no_calendar_has() {
        let date = read_virtual_date("2026-02-30").unwrap();
        assert_eq!(virtual_date(date), "2026-02-30");
        assert!(read_virtual_date("2026-02").is_err() && read_virtual_date("2026-13-01").is_err());
    }

    #[test]
    fn only_one_value_is_one() {
        assert_eq!(one(vec![1]), Some(1));
        assert_eq!(one::<u8>(vec![]), None);
        assert_eq!(one(vec![1, 2]), None);
    }
}
