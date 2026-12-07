//! The coded lead times of the version 2 parameters of direct debits
//! [Messages D "Minimale Vorlaufzeit SEPA-Lastschrift", "Maximale
//! Vorlaufzeit SEPA-Lastschrift", "Minimale Vorlaufzeit
//! SEPA-Firmenlastschrift", "Maximale Vorlaufzeit SEPA-Firmenlastschrift"].
//!
//! Each is one `an ..99` element holding entries separated by semicolons
//! ("Die einzelnen Informationen sind per Semikolon voneinander zu
//! trennen"; the table is "kein FinTS-Format"), the
//! fields of an entry also separated by semicolons:
//!
//! | Element | Fields of an entry |
//! |---|---|
//! | Minimale Vorlaufzeit SEPA-Lastschrift | Lastschriftarten (code), SequenceType (code), days (`num ..4`), cut-off time (`tim`) |
//! | Maximale Vorlaufzeit SEPA-Lastschrift | Lastschriftarten (code), SequenceType (code), days (`num ..4`) |
//! | Minimale Vorlaufzeit SEPA-Firmenlastschrift | SequenceType (code), days, cut-off time |
//! | Maximale Vorlaufzeit SEPA-Firmenlastschrift | SequenceType (code), days |
//!
//! The example of the standard for CORE and COR1 combined:
//! `0;1;2;120000;0;2;5;120000;1;0;1;120000` (CORE FNAL/RCUR 2 days, CORE
//! FRST/OOFF 5 days, COR1 all 1 day, each by 12:00). Minimum lead times are
//! business days, maximum lead times calendar days.
//!
//! The readers take the text of the element as the bank sent it and refuse
//! it whole where any entry does not follow the coding: a lead time read
//! wrongly would let an order miss its date.

use std::fmt;

use crate::types::Time;

/// "Unterstützte SEPA-Lastschriftarten, codiert" [Messages D]: the schemes
/// an entry applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CodedSchemes {
    /// `0`: CORE.
    Core,
    /// `1`: COR1.
    Cor1,
    /// `2`: CORE and COR1.
    CoreAndCor1,
}

/// "SequenceType, codiert" [Messages D]: the sequence types an entry
/// applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CodedSequences {
    /// `0`: FNAL, RCUR, FRST, OOFF.
    All,
    /// `1`: FNAL, RCUR.
    Recurring,
    /// `2`: FRST, OOFF.
    First,
}

/// One entry of a minimum lead time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinimumLeadTime {
    /// The schemes; `None` in the B2B element, which has no such field.
    pub schemes: Option<CodedSchemes>,
    /// The sequence types.
    pub sequences: CodedSequences,
    /// Business days before the collection date ("Minimale
    /// SEPA-Vorlaufzeit").
    pub days: u16,
    /// The time of day by which the order must reach the bank on the last
    /// of those days ("CutOff-Zeit", `tim`).
    pub cutoff: Time,
}

/// One entry of a maximum lead time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaximumLeadTime {
    /// The schemes; `None` in the B2B element.
    pub schemes: Option<CodedSchemes>,
    /// The sequence types.
    pub sequences: CodedSequences,
    /// Calendar days the order may be given before the collection date
    /// ("Maximale SEPA-Vorlaufzeit").
    pub days: u16,
}

/// The text of a lead time element does not follow its coding: a field
/// count that does not fit, an unknown code, a number or time that is
/// none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLeadTimes;

impl fmt::Display for InvalidLeadTimes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the lead times do not follow their coding")
    }
}

impl std::error::Error for InvalidLeadTimes {}

/// The entries of "Minimale Vorlaufzeit SEPA-Lastschrift" (CORE, COR1).
///
/// # Errors
///
/// [`InvalidLeadTimes`] where the text does not follow the coding.
pub fn minimum(text: &str) -> Result<Vec<MinimumLeadTime>, InvalidLeadTimes> {
    entries(text, 4, |fields| match fields {
        [schemes, sequences, days, cutoff] => Ok(MinimumLeadTime {
            schemes: Some(coded_schemes(schemes)?),
            sequences: coded_sequences(sequences)?,
            days: self::days(days)?,
            cutoff: self::cutoff(cutoff)?,
        }),
        _ => Err(InvalidLeadTimes),
    })
}

/// The entries of "Maximale Vorlaufzeit SEPA-Lastschrift" (CORE, COR1).
///
/// # Errors
///
/// [`InvalidLeadTimes`] where the text does not follow the coding.
pub fn maximum(text: &str) -> Result<Vec<MaximumLeadTime>, InvalidLeadTimes> {
    entries(text, 3, |fields| match fields {
        [schemes, sequences, days] => Ok(MaximumLeadTime {
            schemes: Some(coded_schemes(schemes)?),
            sequences: coded_sequences(sequences)?,
            days: self::days(days)?,
        }),
        _ => Err(InvalidLeadTimes),
    })
}

/// The entries of "Minimale Vorlaufzeit SEPA-Firmenlastschrift" (B2B):
/// without the scheme field.
///
/// # Errors
///
/// [`InvalidLeadTimes`] where the text does not follow the coding.
pub fn b2b_minimum(text: &str) -> Result<Vec<MinimumLeadTime>, InvalidLeadTimes> {
    entries(text, 3, |fields| match fields {
        [sequences, days, cutoff] => Ok(MinimumLeadTime {
            schemes: None,
            sequences: coded_sequences(sequences)?,
            days: self::days(days)?,
            cutoff: self::cutoff(cutoff)?,
        }),
        _ => Err(InvalidLeadTimes),
    })
}

/// The entries of "Maximale Vorlaufzeit SEPA-Firmenlastschrift" (B2B):
/// without the scheme field.
///
/// # Errors
///
/// [`InvalidLeadTimes`] where the text does not follow the coding.
pub fn b2b_maximum(text: &str) -> Result<Vec<MaximumLeadTime>, InvalidLeadTimes> {
    entries(text, 2, |fields| match fields {
        [sequences, days] => {
            Ok(MaximumLeadTime { schemes: None, sequences: coded_sequences(sequences)?, days: self::days(days)? })
        }
        _ => Err(InvalidLeadTimes),
    })
}

/// The entries of `text`: its fields separated by semicolons, `width` per
/// entry, each entry read by `entry`. At least one entry; a field count
/// that is no multiple of `width` is refused.
fn entries<T>(
    text: &str,
    width: usize,
    entry: impl Fn(&[&str]) -> Result<T, InvalidLeadTimes>,
) -> Result<Vec<T>, InvalidLeadTimes> {
    let fields: Vec<&str> = text.split(';').collect();
    if text.is_empty() || fields.len().checked_rem(width) != Some(0) {
        return Err(InvalidLeadTimes);
    }
    fields.chunks(width).map(entry).collect()
}

/// "Unterstützte SEPA-Lastschriftarten, codiert": `0`, `1` or `2`.
fn coded_schemes(field: &str) -> Result<CodedSchemes, InvalidLeadTimes> {
    match field {
        "0" => Ok(CodedSchemes::Core),
        "1" => Ok(CodedSchemes::Cor1),
        "2" => Ok(CodedSchemes::CoreAndCor1),
        _ => Err(InvalidLeadTimes),
    }
}

/// "SequenceType, codiert": `0`, `1` or `2`.
fn coded_sequences(field: &str) -> Result<CodedSequences, InvalidLeadTimes> {
    match field {
        "0" => Ok(CodedSequences::All),
        "1" => Ok(CodedSequences::Recurring),
        "2" => Ok(CodedSequences::First),
        _ => Err(InvalidLeadTimes),
    }
}

/// Days, `num ..4`: one to four digits.
fn days(field: &str) -> Result<u16, InvalidLeadTimes> {
    let digits = (1..=4).contains(&field.len()) && field.bytes().all(|byte| byte.is_ascii_digit());
    if !digits {
        return Err(InvalidLeadTimes);
    }
    field.parse().map_err(|_| InvalidLeadTimes)
}

/// "CutOff-Zeit", `tim`: `hhmmss` [Formals B.4.2].
fn cutoff(field: &str) -> Result<Time, InvalidLeadTimes> {
    if field.len() != 6 || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(InvalidLeadTimes);
    }
    let part = |range: std::ops::Range<usize>| field.get(range).and_then(|digits| digits.parse::<u8>().ok());
    match (part(0..2), part(2..4), part(4..6)) {
        (Some(hour), Some(minute), Some(second)) => Time::new(hour, minute, second).map_err(|_| InvalidLeadTimes),
        _ => Err(InvalidLeadTimes),
    }
}
