//! When the parameter data were received, and when fresh ones are due.
//!
//! Banks change their parameter data without always raising the version (a
//! new `HKTAN` version, the payee check segments of October 2025), and some
//! send reduced BPD in an anonymous dialog. The client asks for fresh data
//! by announcing version 0 in `HKVVB` (Formals C.3.1.3): the bank then sends
//! its current BPD and UPD.

use crate::persist::{Fields, Found};
use crate::types::Date;

use super::StateError;

const FIELD_BANK: u16 = 1;
const FIELD_USER: u16 = 2;
const FIELD_ANONYMOUS: u16 = 3;
const FIELD_REFRESH: u16 = 4;

/// When the bank and user parameter data were received, and whether fresh
/// ones were asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParametersAge {
    pub(super) bank_received: Option<Date>,
    pub(super) user_received: Option<Date>,
    /// The BPD came from an anonymous dialog and lack the PIN/TAN
    /// parameters (`HIPINS`, `HITANS`) an authenticated dialog needs.
    pub(super) bank_reduced: bool,
    pub(super) refresh: bool,
}

impl ParametersAge {
    /// The day the bank parameter data were last received.
    pub fn bank_received(&self) -> Option<Date> {
        self.bank_received
    }

    /// The day the user parameter data were last received.
    pub fn user_received(&self) -> Option<Date> {
        self.user_received
    }

    /// Whether the bank parameter data came from an anonymous dialog and
    /// lack the PIN/TAN parameters (`HIPINS`, `HITANS`): a bank may send
    /// fewer parameters there than in an authenticated dialog, so the
    /// first authenticated initialisation asks again.
    pub fn bank_reduced(&self) -> bool {
        self.bank_reduced
    }

    /// Whether fresh parameter data were asked for
    /// ([`AccessState::refresh_parameters`](super::AccessState::refresh_parameters))
    /// and have not arrived yet.
    pub fn refresh_requested(&self) -> bool {
        self.refresh
    }

    /// Whether the next initialisation asks for the BPD again: on request,
    /// when they are `max_days` old or older, and in an authenticated dialog
    /// when an anonymous one left them reduced.
    pub(crate) fn bank_due(&self, today: Date, max_days: u16, authenticated: bool) -> bool {
        self.refresh || (authenticated && self.bank_reduced) || stale(self.bank_received, today, max_days)
    }

    /// Whether the next initialisation asks for the UPD again.
    pub(crate) fn user_due(&self, today: Date, max_days: u16) -> bool {
        self.refresh || stale(self.user_received, today, max_days)
    }

    pub(super) fn to_bytes(self) -> Vec<u8> {
        let mut fields = Fields::new();
        if let Some(date) = self.bank_received {
            fields.number(FIELD_BANK, date_number(date));
        }
        if let Some(date) = self.user_received {
            fields.number(FIELD_USER, date_number(date));
        }
        fields.flag(FIELD_ANONYMOUS, self.bank_reduced).flag(FIELD_REFRESH, self.refresh).finish()
    }

    pub(super) fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        let found = Found::read(bytes)?;
        Ok(Self {
            bank_received: found.number(FIELD_BANK)?.map(number_date).transpose()?,
            user_received: found.number(FIELD_USER)?.map(number_date).transpose()?,
            bank_reduced: found.flag(FIELD_ANONYMOUS)?,
            refresh: found.flag(FIELD_REFRESH)?,
        })
    }
}

/// Parameter data of unknown age count as stale: asking again costs one
/// answer with the full parameter data.
fn stale(received: Option<Date>, today: Date, max_days: u16) -> bool {
    received.is_none_or(|received| received.days_until(today) >= i64::from(max_days))
}

#[allow(clippy::arithmetic_side_effects, reason = "a valid date: at most 99 991 231")]
fn date_number(date: Date) -> u64 {
    u64::from(date.year()) * 10_000 + u64::from(date.month()) * 100 + u64::from(date.day())
}

fn number_date(number: u64) -> Result<Date, StateError> {
    let part = |value: u64| u8::try_from(value).map_err(|_| StateError::Corrupt);
    let year = u16::try_from(number / 10_000).map_err(|_| StateError::Corrupt)?;
    Date::new(year, part(number / 100 % 100)?, part(number % 100)?).map_err(|_| StateError::Corrupt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u8) -> Date {
        Date::new(2026, 12, day).unwrap()
    }

    #[test]
    fn parameters_are_due_once_they_reach_the_maximum_age() {
        let age = ParametersAge { bank_received: Some(date(1)), user_received: Some(date(3)), ..Default::default() };
        assert!(!age.bank_due(date(7), 7, true), "six days old");
        assert!(age.bank_due(date(8), 7, true), "seven days old");
        assert!(!age.user_due(date(9), 7));
        assert!(age.user_due(date(10), 7));
        assert!(age.bank_due(date(1), 0, false), "a maximum age of 0 asks every time");
    }

    #[test]
    fn reduced_bank_parameters_are_due_in_the_first_authenticated_dialog() {
        let age = ParametersAge { bank_received: Some(date(1)), bank_reduced: true, ..Default::default() };
        assert!(!age.bank_due(date(1), 7, false));
        assert!(age.bank_due(date(1), 7, true));
    }

    #[test]
    fn a_requested_refresh_makes_both_due() {
        let age = ParametersAge {
            bank_received: Some(date(1)),
            user_received: Some(date(1)),
            refresh: true,
            ..Default::default()
        };
        assert!(age.bank_due(date(1), 7, true) && age.user_due(date(1), 7));
    }

    #[test]
    fn the_age_survives_a_round_trip() {
        let age =
            ParametersAge { bank_received: Some(date(6)), user_received: None, bank_reduced: true, refresh: true };
        assert_eq!(ParametersAge::from_bytes(&age.to_bytes()), Ok(age));
        let damaged = Fields::new().number(FIELD_BANK, 20_261_301).finish();
        assert_eq!(ParametersAge::from_bytes(&damaged), Err(StateError::Corrupt));
    }
}
