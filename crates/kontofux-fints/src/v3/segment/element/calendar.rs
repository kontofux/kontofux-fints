//! Date and time formats: `dat`, `vdat`, `tim` (Formals B.4.2).

use super::number::fixed_digits;
use super::{Element, ElementError, Format, owned_text};
use crate::types::{Date, Time, VirtualDate};
use crate::v3::wire::RawValue;

/// `JJJJMMTT` as year, month and day; the ranges are checked by the type.
fn ymd(value: &RawValue<'_>) -> Result<(u16, u8, u8), ElementError> {
    let number = fixed_digits(value, 8)?;
    let year = u16::try_from(number / 10_000).map_err(|_| ElementError::OutOfRange)?;
    let month = u8::try_from(number / 100 % 100).map_err(|_| ElementError::OutOfRange)?;
    let day = u8::try_from(number % 100).map_err(|_| ElementError::OutOfRange)?;
    Ok((year, month, day))
}

impl Element for Date {
    /// `dat`: `JJJJMMTT`, every existing date (Formals B.4.2).
    const FORMAT: Format = Format::Date;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let (year, month, day) = ymd(value)?;
        Date::new(year, month, day).map_err(|_| ElementError::OutOfRange)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&format!("{:04}{:02}{:02}", self.year(), self.month(), self.day()))
    }
}

impl Element for VirtualDate {
    /// `vdat`: `JJJJMMTT` with 31 days in every month (Formals B.4.2).
    const FORMAT: Format = Format::VirtualDate;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let (year, month, day) = ymd(value)?;
        VirtualDate::new(year, month, day).map_err(|_| ElementError::OutOfRange)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&format!("{:04}{:02}{:02}", self.year(), self.month(), self.day()))
    }
}

impl Element for Time {
    /// `tim`: `hhmmss`, a valid time of day (Formals B.4.2).
    const FORMAT: Format = Format::Time;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        let number = fixed_digits(value, 6)?;
        let part = |divisor: u64| {
            number.checked_div(divisor).and_then(|high| u8::try_from(high % 100).ok()).ok_or(ElementError::OutOfRange)
        };
        Time::new(part(10_000)?, part(100)?, part(1)?).map_err(|_| ElementError::OutOfRange)
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&format!("{:02}{:02}{:02}", self.hour(), self.minute(), self.second()))
    }
}
