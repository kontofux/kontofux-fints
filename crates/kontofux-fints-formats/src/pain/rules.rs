//! The rules every value of a written document must follow ([DK 2.1],
//! [DK 2.3]): lengths, character sets, codes, amounts and times. Each
//! check names the field it refuses.

use super::model::Created;
use crate::charset::{self, CharacterSet};
use crate::diag::WriteError;
use crate::types::{Decimal, check_digits_hold};

/// Names of parties: "Names of all involved parties have 70 characters at
/// maximum" ([DK 2.1]).
pub(crate) const NAME: usize = 70;
/// Unstructured remittance information, `Max140Text` ([DK 2.2.1.7]).
pub(crate) const REMITTANCE: usize = 140;
/// Identifications and references, `Max35Text`.
pub(crate) const IDENTIFICATION: usize = 35;
/// The largest amount in cents: 999 999 999.99 ([DK 2.3.3]).
const MAX_CENTS: i64 = 99_999_999_999;
/// The largest control sum in cents: `CtrlSum` is a `DecimalNumber` of at
/// most 18 digits ([XSD pain.001.001.03_GBIC_3, pain.001.001.09_GBIC_5]
/// `totalDigits` 18), written with two places.
const MAX_TOTAL_CENTS: i64 = 999_999_999_999_999_999;

/// A text of 1 to `max` characters that is not only blanks ([DK 2.1]
/// "Text Field Configuration").
fn length(field: &'static str, value: &str, max: usize) -> Result<(), WriteError> {
    let count = value.chars().count();
    if count == 0 || count > max || value.trim().is_empty() {
        return Err(WriteError::Length { field, max });
    }
    Ok(())
}

/// A name or remittance text: its length, and characters of `characters`
/// only.
pub(crate) fn text(field: &'static str, value: &str, max: usize, characters: CharacterSet) -> Result<(), WriteError> {
    length(field, value, max)?;
    charset::check_in(value, characters).map_err(|character| WriteError::InvalidCharacter { field, character })
}

/// An identification or reference: at most 35 characters of the basic set,
/// whatever the policy, and the slash rules ([DK 2.3.1]; EPC230-15).
pub(crate) fn identification(field: &'static str, value: &str) -> Result<(), WriteError> {
    length(field, value, IDENTIFICATION)?;
    charset::check_reference(value).map_err(|character| WriteError::InvalidCharacter { field, character })
}

/// A structured creditor reference (`CdtrRefInf/Ref` of type `SCOR`): an
/// identification, and, where it is an ISO 11649 reference (`RF`, two
/// check digits, up to 21 letters and digits), with check digits that
/// hold (ISO 7064, mod 97), so that the payee's bank does not reject it.
pub(crate) fn creditor_reference(value: &str) -> Result<(), WriteError> {
    identification("Ref", value)?;
    let Some(rest) = value.strip_prefix("RF") else { return Ok(()) };
    let shaped = (3..=23).contains(&rest.len())
        && rest.bytes().take(2).all(|byte| byte.is_ascii_digit())
        && rest.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
    if shaped && check_digits_hold(value.as_bytes()) { Ok(()) } else { Err(WriteError::Code { field: "Ref" }) }
}

/// A code of an external ISO 20022 code list: four upper-case letters or
/// digits ([DK 2.3.2]).
pub(crate) fn code(field: &'static str, value: &str) -> Result<(), WriteError> {
    let valid = value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
    if valid { Ok(()) } else { Err(WriteError::Code { field }) }
}

/// An amount in euro as cents: between 0.01 and 999 999 999.99 with no
/// fraction of a cent ([DK 2.3.3]).
pub(crate) fn amount(value: Decimal) -> Result<i64, WriteError> {
    value.to_minor_units(2).filter(|cents| (1..=MAX_CENTS).contains(cents)).ok_or(WriteError::Amount)
}

/// The sum of amounts in cents for `CtrlSum`: refused when it does not fit
/// the element (or `i64`), so that a document never carries a wrong sum.
pub(crate) fn total(cents: &[i64]) -> Result<i64, WriteError> {
    cents
        .iter()
        .try_fold(0i64, |sum, cents| sum.checked_add(*cents))
        .filter(|sum| *sum <= MAX_TOTAL_CENTS)
        .ok_or(WriteError::Amount)
}

/// `CreDtTm`: `YYYY-MM-DDThh:mm:ss`, local time without a zone.
pub(crate) fn created(created: Created) -> Result<String, WriteError> {
    if created.hour > 23 || created.minute > 59 || created.second > 59 {
        return Err(WriteError::InvalidTime);
    }
    Ok(format!("{}T{:02}:{:02}:{:02}", created.date, created.hour, created.minute, created.second))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Date;

    #[test]
    fn texts_have_a_length_and_a_character_set() {
        assert_eq!(text("Nm", "Jörg & Söhne * 5 $ 3 %", NAME, CharacterSet::Dk), Ok(()));
        assert_eq!(text("Nm", "  ", NAME, CharacterSet::Dk), Err(WriteError::Length { field: "Nm", max: NAME }));
        let refused = text("Nm", "Jörg", NAME, CharacterSet::Epc).unwrap_err();
        assert!(matches!(refused, WriteError::InvalidCharacter { field: "Nm", .. }));
    }

    #[test]
    fn an_rf_creditor_reference_needs_its_check_digits() {
        // ISO 11649.
        assert_eq!(creditor_reference("RF18539007547034"), Ok(()));
        assert!(creditor_reference("RF18 5390 0754 7034").is_err());
        for wrong in ["RF19539007547034", "RF1", "RFAB539007547034", "RF18539007547034abc"] {
            assert!(creditor_reference(wrong).is_err(), "{wrong}");
        }
        // Not an ISO 11649 reference: checked as an identification only.
        assert_eq!(creditor_reference("R-2026-0042"), Ok(()));
    }

    #[test]
    fn identifications_stay_in_the_basic_set() {
        assert_eq!(identification("MsgId", "MSG-1/2"), Ok(()));
        assert!(matches!(identification("MsgId", "MSG*1"), Err(WriteError::InvalidCharacter { .. })));
        assert_eq!(identification("MsgId", ""), Err(WriteError::Length { field: "MsgId", max: 35 }));
    }

    #[test]
    fn the_creation_time_is_a_time_of_day() {
        let at = |hour, minute, second| Created { date: Date::new(2026, 11, 18).unwrap(), hour, minute, second };
        assert_eq!(created(at(23, 59, 59)).as_deref(), Ok("2026-11-18T23:59:59"));
        assert_eq!(created(at(0, 0, 5)).as_deref(), Ok("2026-11-18T00:00:05"));
        for invalid in [at(24, 0, 0), at(0, 60, 0), at(0, 0, 60)] {
            assert_eq!(created(invalid), Err(WriteError::InvalidTime));
        }
    }

    #[test]
    fn amounts_are_cents_within_the_scheme() {
        assert_eq!(amount(Decimal::new(1_500, 3).unwrap()), Ok(150));
        assert_eq!(amount(Decimal::new(1_501, 3).unwrap()), Err(WriteError::Amount));
        assert_eq!(total(&[i64::MAX, 1]), Err(WriteError::Amount));
        assert_eq!(total(&[1, 2]), Ok(3));
    }

    #[test]
    fn the_control_sum_has_at_most_eighteen_digits() {
        // [XSD pain.001.001.03_GBIC_3, pain.001.001.09_GBIC_5] `CtrlSum` is a
        // `DecimalNumber` of at most 18 digits, written with two places:
        // 9 999 999 999 999 999.99 is the largest sum a document can carry.
        assert_eq!(total(&[999_999_999_999_999_998, 1]), Ok(999_999_999_999_999_999));
        assert_eq!(total(&[999_999_999_999_999_999, 1]), Err(WriteError::Amount));
        assert_eq!(total(&[MAX_CENTS; 3]), Ok(3 * MAX_CENTS));
    }
}
