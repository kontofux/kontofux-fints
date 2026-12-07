//! Standing orders between the scenario's values and the segments'
//! groups "Dauerauftragdetails" and "Aussetzung" [Messages D].

use kontofux_fints::op::{ScheduleUnit, StandingOrderSchedule};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::standing::{StandingOrderDetails, Suspension, SuspensionEnd, TimeUnit};
use kontofux_fints::v3::segment::group::Btg;

use super::super::common::num;
use crate::bank::standing::MockSuspension;

/// The schedule of "Dauerauftragdetails"; `None` for values out of range.
pub(super) fn schedule(details: &StandingOrderDetails) -> Option<StandingOrderSchedule> {
    let every = u8::try_from(details.rhythm.get()).ok()?;
    let day = u8::try_from(details.day.get()).ok()?;
    let schedule = match details.unit {
        TimeUnit::Month => StandingOrderSchedule::monthly(details.first, every, day).ok()?,
        TimeUnit::Week => StandingOrderSchedule::weekly(details.first, every, day).ok()?,
        TimeUnit::Other(_) => return None,
    };
    Some(match details.last {
        Some(last) => schedule.until(last),
        None => schedule,
    })
}

/// "Dauerauftragdetails" of a schedule.
pub(super) fn details(schedule: &StandingOrderSchedule) -> Result<StandingOrderDetails, EncodeError> {
    Ok(StandingOrderDetails {
        first: schedule.first(),
        unit: match schedule.unit() {
            ScheduleUnit::Weekly => TimeUnit::Week,
            _ => TimeUnit::Month,
        },
        rhythm: num(u64::from(schedule.every()))?,
        day: num(u64::from(schedule.day()))?,
        last: schedule.last(),
    })
}

/// "Aussetzung" of a suspension.
pub(super) fn suspension(suspension: &MockSuspension) -> Result<Suspension, EncodeError> {
    let end = match (suspension.until, suspension.count) {
        (Some(until), _) => SuspensionEnd::Until(until),
        (None, Some(count)) => SuspensionEnd::Count(num(u64::from(count))?),
        (None, None) => return Err(EncodeError::Missing { field: "suspension" }),
    };
    Ok(Suspension {
        yearly: suspension.yearly,
        from: suspension.from,
        end,
        different_amount: suspension.amount.map(|amount| Btg { value: amount.value, currency: amount.currency }),
    })
}
