//! What every order is checked for before anything is sent: names in the
//! DK set naming the party, the purpose converted visibly
//! (docs/API.md §3.5), identifications, euro amounts, execution
//! dates against the bank's lead days, the record's capacity
//! (docs/API.md §3.5), and the identification of the payment document.

use std::ops::RangeInclusive;

use kontofux_fints::env::EntropyError;
use kontofux_fints::error::SecurityError;
use kontofux_fints::outcome::Unsettled;
use kontofux_fints::types::{Currency, Date, Decimal, Timestamp};
use kontofux_fints_formats::charset::{self, CharacterSet, InvalidCharacter};
use kontofux_fints_formats::pain001::Created;
use kontofux_fints_formats::{Amount, WriteError};

use super::prepared::FieldConversion;
use super::summary::Payment;
use crate::error::{Error, Field, FieldError, FieldProblem};

/// The most characters of a name (`Max70Text`).
const NAME_MAX: usize = 70;
/// The most characters of a purpose (`Ustrd`, `Max140Text`).
const PURPOSE_MAX: usize = 140;
/// The most characters of an identification (`Max35Text`).
const ID_MAX: usize = 35;

/// What the checks of one order collect: the conversions to show, and the
/// transaction of a batch the checks are at.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    pub(crate) conversions: Vec<FieldConversion>,
    pub(crate) transaction: Option<usize>,
}

impl Checked {
    /// `problem` with `field`, in the transaction the checks are at.
    fn error(&self, field: Field, problem: FieldProblem) -> FieldError {
        let error = FieldError::new(field, problem);
        match self.transaction {
            Some(index) => error.in_transaction(index),
            None => error,
        }
    }

    fn character(&self, field: Field, invalid: InvalidCharacter) -> FieldError {
        let InvalidCharacter { character, position } = invalid;
        self.error(field, FieldProblem::Character { character, position })
    }

    /// A name as written: DK set, at most 70 characters, not empty.
    pub(crate) fn name(&self, field: Field, name: &str) -> Result<String, FieldError> {
        if name.trim().is_empty() {
            return Err(self.error(field, FieldProblem::Missing));
        }
        charset::check_in(name, CharacterSet::Dk).map_err(|invalid| self.character(field, invalid))?;
        self.length(field, name, NAME_MAX)?;
        Ok(name.to_owned())
    }

    /// A name only the bank and the user see: what an element holds
    /// (ISO 8859-1 without control characters), at most 70 characters, not
    /// empty.
    pub(crate) fn text(&self, field: Field, text: &str) -> Result<(), FieldError> {
        if text.trim().is_empty() {
            return Err(self.error(field, FieldProblem::Missing));
        }
        let held = |character: char| matches!(u32::from(character), 0x20..=0x7E | 0xA0..=0xFF);
        if let Some((position, character)) = text.chars().enumerate().find(|(_, character)| !held(*character)) {
            return Err(self.error(field, FieldProblem::Character { character, position }));
        }
        self.length(field, text, NAME_MAX)
    }

    /// The ordering party's name: `own` checked as written; otherwise the
    /// account holder's name from the bank, converted where it is outside
    /// the DK set. It is the user's own name, which the bank replaces with
    /// its records anyway; the conversion is listed with the others.
    pub(crate) fn ordering_name(
        &mut self,
        field: Field,
        own: Option<&str>,
        holder: &str,
    ) -> Result<String, FieldError> {
        match own {
            Some(own) => self.name(field, own),
            None => self.bank_name(field, holder),
        }
    }

    /// A name the bank gave: as it is, or converted where it is outside the
    /// DK set, which the user could not correct. The conversion is listed
    /// with the others.
    pub(crate) fn bank_name(&mut self, field: Field, name: &str) -> Result<String, FieldError> {
        if name.trim().is_empty() || charset::check_in(name, CharacterSet::Dk).is_ok() {
            return self.name(field, name);
        }
        let converted = self.convert(field, "Nm", name)?;
        self.length(field, &converted, NAME_MAX)?;
        Ok(converted)
    }

    /// The purpose as it will be sent: converted to the basic SEPA set
    /// unless `keep`, at most 140 characters; `None` for none.
    pub(crate) fn purpose(&mut self, purpose: &str, keep: bool) -> Result<Option<String>, FieldError> {
        if purpose.is_empty() {
            return Ok(None);
        }
        let sent = match keep {
            true => {
                charset::check_in(purpose, CharacterSet::Dk)
                    .map_err(|invalid| self.character(Field::Purpose, invalid))?;
                purpose.to_owned()
            }
            false => self.convert(Field::Purpose, "Ustrd", purpose)?,
        };
        self.length(Field::Purpose, &sent, PURPOSE_MAX)?;
        Ok(Some(sent))
    }

    /// `text` converted to the basic SEPA set; a changed text is listed.
    fn convert(&mut self, field: Field, element: &'static str, text: &str) -> Result<String, FieldError> {
        let conversion =
            charset::convert(element, text).map_err(|unconvertible| self.character(field, unconvertible.character))?;
        let sent = conversion.converted().to_owned();
        if !conversion.is_unchanged() {
            self.conversions.push(FieldConversion::new(field, self.transaction, conversion));
        }
        Ok(sent)
    }

    /// An identification (end-to-end id, mandate reference): SEPA
    /// characters without leading, trailing or double `/`, at most 35.
    pub(crate) fn identification(&self, field: Field, id: &str) -> Result<(), FieldError> {
        if id.is_empty() {
            return Err(self.error(field, FieldProblem::Missing));
        }
        charset::check_reference(id).map_err(|invalid| self.character(field, invalid))?;
        self.length(field, id, ID_MAX)
    }

    /// The end-to-end id of a transaction as it will be sent: `given`,
    /// checked; without one, in a batch (`generate`: the document and the
    /// transaction's position), the id generated for it, so the bank's
    /// per-transaction reports can be matched. It
    /// must differ from the ids of the `earlier` transactions (a status
    /// report names a transaction by it).
    pub(crate) fn end_to_end_id(
        &self,
        given: Option<&str>,
        generate: Option<(DocumentId, usize)>,
        earlier: &[Payment],
    ) -> Result<Option<String>, FieldError> {
        let id = match (given, generate) {
            (Some(given), _) => {
                self.identification(Field::EndToEndId, given)?;
                Some(given.to_owned())
            }
            (None, Some((document, index))) => Some(generated_end_to_end_id(document, index)),
            (None, None) => None,
        };
        let repeated = |id: &str| earlier.iter().any(|payment| payment.end_to_end_id.as_deref() == Some(id));
        match id {
            Some(id) if repeated(&id) => Err(self.error(Field::EndToEndId, FieldProblem::Duplicate)),
            id => Ok(id),
        }
    }

    /// The value of a euro amount.
    pub(crate) fn euro(&self, amount: Amount) -> Result<Decimal, FieldError> {
        match amount.currency == Currency::EUR {
            true => Ok(amount.value),
            false => Err(self.error(Field::Amount, FieldProblem::NotEuro)),
        }
    }

    fn length(&self, field: Field, text: &str, max: usize) -> Result<(), FieldError> {
        match text.chars().count() > max {
            true => Err(self.error(field, FieldProblem::TooLong { max })),
            false => Ok(()),
        }
    }
}

/// Refuses an execution date outside `lead` days from `today`: from the
/// bank's least lead time to its most ("Minimale/Maximale Vorlaufzeit"
/// [Messages D]); without the bank's figures, from tomorrow on.
pub(crate) fn execution_date(date: Date, today: Date, lead: Option<RangeInclusive<u16>>) -> Result<(), Error> {
    let (min, max) = lead.map_or((1, None), |lead| (*lead.start(), Some(*lead.end())));
    let after = |days: u16| today.checked_add_days(i64::from(days)).unwrap_or(today);
    let (earliest, latest) = (after(min), max.map(after));
    if date < earliest || latest.is_some_and(|latest| date > latest) {
        return Err(Error::DateOutOfRange { earliest, latest });
    }
    Ok(())
}

/// Refuses a new order while the record holds `accepted` and `in_doubt`
/// orders up to its capacity `limit` (docs/API.md §3.5).
pub(crate) fn capacity(accepted: usize, in_doubt: usize, limit: usize) -> Result<(), Error> {
    match accepted.saturating_add(in_doubt) >= limit {
        true => Err(Error::OrdersUnsettled(Unsettled::new(accepted, in_doubt, limit))),
        false => Ok(()),
    }
}

/// Refuses an empty batch and one larger than `max`, the bank's maximum
/// where it gives one.
pub(crate) fn batch_size(count: usize, max: Option<u32>) -> Result<(), FieldError> {
    if count == 0 {
        return Err(FieldError::new(Field::Transactions, FieldProblem::Missing));
    }
    match max {
        Some(max) if u32::try_from(count).map_or(true, |count| count > max) => {
            Err(FieldError::new(Field::Transactions, FieldProblem::TooMany { max }))
        }
        _ => Ok(()),
    }
}

/// What identifies one payment document: the time it is created and 64
/// random bits of the access's entropy source.
pub(crate) type DocumentId = (Timestamp, [u8; 8]);

/// The identification of a new payment document at `now`, with random bits
/// from `fill`. Banks use the message id to recognise a document submitted
/// twice, so two documents must never share one.
/// Refused when the clock could not tell the time: every document would
/// then be dated 1970.
pub(crate) fn document_id(
    now: Timestamp,
    fill: impl FnOnce(&mut [u8]) -> Result<(), EntropyError>,
) -> Result<DocumentId, Error> {
    if now == Timestamp::EPOCH {
        return Err(WriteError::InvalidTime.into());
    }
    let mut nonce = [0u8; 8];
    fill(&mut nonce).map_err(|error| Error::from(kontofux_fints::Error::Security(SecurityError::Entropy(error))))?;
    Ok((now, nonce))
}

/// The message id of a payment document (`MsgId`, at most 35 characters):
/// `HB`, the creation time to the second and the random bits in
/// hexadecimal, 33 characters.
pub(crate) fn message_id((now, nonce): DocumentId) -> String {
    let (date, time) = (now.date(), now.time());
    let random: String = nonce.iter().map(|byte| format!("{byte:02X}")).collect();
    format!(
        "HB{:04}{:02}{:02}{:02}{:02}{:02}-{random}",
        date.year(),
        date.month(),
        date.day(),
        time.hour(),
        time.minute(),
        time.second(),
    )
}

/// The end-to-end id generated for the transaction at `index` (from zero)
/// of a batch without one: the document's random bits in hexadecimal and
/// the transaction's number, SEPA characters only; within the 35
/// characters of `EndToEndId` for any batch below 10^18 transactions. Unique in the batch, and with the
/// random bits unlike those of other documents; the same whenever the
/// order is written again, so a kept order reads back with the same ids.
pub(crate) fn generated_end_to_end_id((_, nonce): DocumentId, index: usize) -> String {
    let random: String = nonce.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("{random}-{}", index.saturating_add(1))
}

/// The creation time of a payment document (`CreDtTm`).
pub(crate) fn created((now, _): DocumentId) -> Created {
    let time = now.time();
    Created { date: now.date(), hour: time.hour(), minute: time.minute(), second: time.second() }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::types::Time;

    use super::*;

    const NONCE: [u8; 8] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF];

    fn date(month: u8, day: u8) -> Date {
        Date::new(2026, month, day).unwrap()
    }

    fn noon() -> Timestamp {
        Timestamp::new(date(11, 18), Time::new(12, 0, 5).unwrap())
    }

    #[test]
    fn a_name_outside_the_dk_set_names_the_party_and_the_character() {
        let error = Checked::default().name(Field::PayeeName, "René").unwrap_err();
        assert_eq!(error.field(), Field::PayeeName);
        assert_eq!(error.problem(), &FieldProblem::Character { character: 'é', position: 3 });
        assert!(Checked::default().name(Field::PayeeName, "Müller & Söhne").is_ok(), "the DK set stays");
    }

    #[test]
    fn the_holders_name_is_converted_visibly_and_an_own_name_strictly() {
        let mut checked = Checked::default();
        assert_eq!(checked.ordering_name(Field::OrderingName, None, "René Müller").unwrap(), "Rene Mueller");
        let [conversion] = checked.conversions.as_slice() else { panic!("one conversion") };
        assert_eq!(
            (conversion.field(), conversion.original(), conversion.sent()),
            (Field::OrderingName, "René Müller", "Rene Mueller")
        );

        let own = checked.ordering_name(Field::OrderingName, Some("René"), "Max").unwrap_err();
        assert!(matches!(own.problem(), FieldProblem::Character { character: 'é', .. }));
        let none = Checked::default().ordering_name(Field::OrderingName, None, "").unwrap_err();
        assert_eq!(none.problem(), &FieldProblem::Missing, "an account without a holder's name needs one");
    }

    #[test]
    fn a_purpose_is_converted_with_every_replacement_listed() {
        let mut checked = Checked { transaction: Some(2), ..Checked::default() };
        let sent = checked.purpose("Rechnung 42 – Café", false).unwrap();
        assert_eq!(sent.as_deref(), Some("Rechnung 42 - Cafe"));
        let [conversion] = checked.conversions.as_slice() else { panic!("one conversion") };
        assert_eq!(conversion.transaction(), Some(2));
        assert_eq!(conversion.replacements().len(), 2);
        assert!(
            checked.purpose("ok", false).unwrap().is_some() && checked.conversions.len() == 1,
            "unchanged: not listed"
        );
    }

    #[test]
    fn a_purpose_without_a_mapping_is_refused_and_a_kept_one_must_be_dk() {
        let error = Checked::default().purpose("Danke ☺", false).unwrap_err();
        assert!(matches!(error.problem(), FieldProblem::Character { character: '☺', position: 6 }), "{error}");
        assert_eq!(Checked::default().purpose("Miete März", true).unwrap().as_deref(), Some("Miete März"));
        assert!(Checked::default().purpose("Café", true).is_err());
        assert!(matches!(
            Checked::default().purpose(&"x".repeat(141), false).unwrap_err().problem(),
            FieldProblem::TooLong { max: 140 }
        ));
    }

    #[test]
    fn execution_dates_follow_the_banks_lead_days() {
        let today = date(12, 6);
        assert!(execution_date(date(12, 8), today, Some(2..=30)).is_ok());
        let error = execution_date(date(12, 7), today, Some(2..=30)).unwrap_err();
        assert!(matches!(error, Error::DateOutOfRange { earliest, latest: Some(latest) }
            if earliest == date(12, 8) && latest == Date::new(2027, 1, 5).unwrap()));
        assert!(execution_date(Date::new(2027, 1, 6).unwrap(), today, Some(2..=30)).is_err());
        assert!(matches!(execution_date(today, today, None), Err(Error::DateOutOfRange { latest: None, .. })));
        assert!(execution_date(date(12, 7), today, None).is_ok());
    }

    #[test]
    fn a_full_record_refuses_new_orders() {
        assert!(capacity(1, 0, 2).is_ok());
        assert!(matches!(capacity(1, 1, 2), Err(Error::OrdersUnsettled(unsettled)) if unsettled.limit() == 2));
    }

    #[test]
    fn a_batch_without_end_to_end_ids_gets_unique_valid_ones() {
        let checked = Checked { transaction: Some(1), ..Checked::default() };
        let id = checked.end_to_end_id(None, Some(((noon(), NONCE), 1)), &[]).unwrap();
        assert_eq!(id.as_deref(), Some("0123456789ABCDEF-2"));
        let index = usize::try_from(999_999_999_999_999_998_u64).unwrap_or(usize::MAX);
        let longest = generated_end_to_end_id((noon(), [0xFF; 8]), index);
        assert!(charset::check_reference(&longest).is_ok() && longest.len() <= ID_MAX, "{longest}");
        assert_ne!(generated_end_to_end_id((noon(), NONCE), 0), generated_end_to_end_id((noon(), [0; 8]), 0));
        assert_eq!(checked.end_to_end_id(None, None, &[]).unwrap(), None, "a single order: none");
        assert_eq!(
            checked.end_to_end_id(Some("RE-1"), Some(((noon(), NONCE), 1)), &[]).unwrap().as_deref(),
            Some("RE-1")
        );
    }

    #[test]
    fn message_ids_of_one_second_differ_by_their_random_bits() {
        assert_eq!(message_id((noon(), NONCE)), "HB20261118120005-0123456789ABCDEF");
        assert_ne!(message_id((noon(), NONCE)), message_id((noon(), [0; 8])));
        assert_eq!(message_id((noon(), [0xFF; 8])).len(), 33, "within the 35 of `MsgId`");
        let without_clock = document_id(Timestamp::EPOCH, |_| Ok(()));
        assert!(matches!(without_clock, Err(Error::Document(WriteError::InvalidTime))));
        let without_entropy = document_id(noon(), |_| Err(EntropyError));
        assert!(matches!(without_entropy, Err(Error::Other(_))));
    }
}
