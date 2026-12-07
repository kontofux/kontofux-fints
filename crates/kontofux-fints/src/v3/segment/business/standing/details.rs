//! The groups that describe one standing order: Dauerauftragdetails in
//! group versions 3 [Messages D] and 4 (\[CR0540\] Data Dictionary), and
//! Aussetzung in group version 3 [Messages D].

use crate::types::{Date, Time};
use crate::v3::segment::element::{Num, VirtualDate};
use crate::v3::segment::field::{Direction, Field, Reader, Violation};
use crate::v3::segment::group::Btg;
use crate::v3::segment::{EncodeError, SegmentError, SegmentWriter};

code_enum! {
    /// Zeiteinheit (`code 1`, element version 2) [Messages D "Zeiteinheit"]:
    /// the unit the Turnus counts in.
    pub enum TimeUnit {
        /// Monat: the order runs every n months.
        Month = "M",
        /// Woche: the order runs every n weeks.
        Week = "W",
    }
}

crate::group! {
    /// Dauerauftragdetails, group version 3 [Messages D "Dauerauftragdetails"]:
    /// when a standing order runs.
    ///
    /// Wire form: `20260201:M:1:1` (from 1 February 2026, every month on the
    /// 1st) or `20260201:M:1:1:20261201` (ending on 1 December 2026).
    ///
    /// The codec enforces the value ranges of the elements: Turnus and
    /// Ausführungstag `> 0`; Turnus 1 to 12 for months and 1 to 52 for weeks
    /// [Messages D "Turnus"]; Ausführungstag 1 to 30 or 97 to 99 for months and
    /// 1 to 7 for weeks [Messages D "Ausführungstage pro Monat", "Ausführungstage
    /// pro Woche"]. Reading refuses other values as `Malformed`, writing as
    /// [`EncodeError::Invalid`]. Whether
    /// the bank allows the value is a matter of its parameters (BPD), checked by
    /// the operation, not by the codec.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct StandingOrderDetails, check = details_rules {
        /// Erstmals ausführen am (`vdat`, M, element version 2): the first
        /// execution; a virtual date, so the 31st exists in every month
        /// [Formals B.4.2].
        first: VirtualDate [M],
        /// Zeiteinheit (`code 1`, M: `M`, `W`).
        unit: TimeUnit [M],
        /// Turnus (`num ..2`, M, `> 0`): every how many months (1 to 12) or
        /// weeks (1 to 52) the order runs.
        rhythm: Num<2> [M],
        /// Ausführungstag (`num ..2`, M, `> 0`): for months the day 1 to 30 or
        /// 97 (Ultimo-2), 98 (Ultimo-1), 99 (Ultimo; the 31st is coded as 99);
        /// for weeks 1 (Monday) to 7 (Sunday).
        day: Num<2> [M],
        /// Letztmals ausführen am (`vdat`, O, element version 2): the last
        /// execution; absent while the order runs until deleted.
        last: Option<VirtualDate> [O],
    }
}

crate::group! {
    /// Dauerauftragdetails, group version 4 (\[CR0540\] Data Dictionary
    /// "Dauerauftragdetails"): version 3 with "Ausführungsuhrzeit" (`tim`, O)
    /// before "Letztmals ausführen am". `HICDB` and `HKCDL` version 2 carry
    /// it; the time is set for instant standing orders only.
    ///
    /// Wire form: `20260201:M:1:1` or `20260201:M:1:1:080000:20261201`.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct StandingOrderDetailsV4, check = details_v4_rules {
        /// Erstmals ausführen am (`vdat`, M).
        first: VirtualDate [M],
        /// Zeiteinheit (`code 1`, M: `M`, `W`).
        unit: TimeUnit [M],
        /// Turnus (`num ..2`, M, `> 0`).
        rhythm: Num<2> [M],
        /// Ausführungstag (`num ..2`, M, `> 0`).
        day: Num<2> [M],
        /// Ausführungsuhrzeit (`tim`, O): only times the bank allows (BPD).
        time: Option<Time> [O],
        /// Letztmals ausführen am (`vdat`, O).
        last: Option<VirtualDate> [O],
    }
}

impl StandingOrderDetailsV4 {
    /// The details without the execution time, as group version 3 has them.
    pub fn without_time(&self) -> StandingOrderDetails {
        StandingOrderDetails { first: self.first, unit: self.unit, rhythm: self.rhythm, day: self.day, last: self.last }
    }
}

impl From<StandingOrderDetails> for StandingOrderDetailsV4 {
    /// The same schedule without an execution time.
    fn from(details: StandingOrderDetails) -> Self {
        Self {
            first: details.first,
            unit: details.unit,
            rhythm: details.rhythm,
            day: details.day,
            time: None,
            last: details.last,
        }
    }
}

/// The value ranges of version 3 hold for version 4 too.
fn details_v4_rules(details: &StandingOrderDetailsV4, direction: Direction) -> Result<(), Violation> {
    details_rules(&details.without_time(), direction)
}

/// The value ranges of [Messages D "Turnus", "Ausführungstag",
/// "Ausführungstage pro Monat", "Ausführungstage pro Woche"], in both
/// directions.
fn details_rules(details: &StandingOrderDetails, _: Direction) -> Result<(), Violation> {
    let (rhythm, day) = (details.rhythm.get(), details.day.get());
    let (rhythms, day_ok) = match details.unit {
        TimeUnit::Month => (1..=12, (1..=30).contains(&day) || (97..=99).contains(&day)),
        TimeUnit::Week => (1..=52, (1..=7).contains(&day)),
        // A unit outside the list has no ranges the library knows.
        TimeUnit::Other(_) => return Ok(()),
    };
    if !rhythms.contains(&rhythm) {
        return Err(Violation::invalid("rhythm"));
    }
    if !day_ok {
        return Err(Violation::invalid("day"));
    }
    Ok(())
}

/// How a suspension ends: "Aussetzen bis" and "Anzahl Aussetzungen" of
/// [`Suspension`] exclude each other, and one of them is mandatory
/// [Messages D "Aussetzung"].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuspensionEnd {
    /// Aussetzen bis (`dat`, C: M if "Anzahl Aussetzungen" is empty, N
    /// otherwise): the last day of the suspension.
    Until(Date),
    /// Anzahl Aussetzungen (`num ..2`, C: M if "Aussetzen bis" is empty, N
    /// otherwise): how many executions are suspended.
    Count(Num<2>),
}

impl Field for SuspensionEnd {
    /// Positions 3 and 4 of [`Suspension`]: exactly one of them is set.
    fn read(reader: &mut Reader<'_, '_>) -> Result<Option<Self>, SegmentError> {
        let until = reader.element::<Date>()?;
        let count = reader.element::<Num<2>>()?;
        match (until, count) {
            (Some(date), None) => Ok(Some(Self::Until(date))),
            (None, Some(count)) => Ok(Some(Self::Count(count))),
            (None, None) => Ok(None),
            (Some(_), Some(_)) => Err(reader.malformed()),
        }
    }

    fn write(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        match self {
            Self::Until(date) => {
                writer.element(date)?;
                writer.skip()
            }
            Self::Count(count) => {
                writer.skip()?;
                writer.element(count)
            }
        }
    }

    fn skip(writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.skip()?;
        writer.skip()
    }

    fn width() -> Option<u16> {
        Some(2)
    }
}

#[cfg(test)]
impl crate::v3::segment::canary::Canary for SuspensionEnd {
    fn canary() -> Self {
        Self::Count(crate::v3::segment::canary::Canary::canary())
    }
}

crate::group! {
    /// Aussetzung, group version 3 [Messages D "Aussetzung"]: a standing order
    /// suspended for a while, or run with a different amount meanwhile.
    ///
    /// Wire form: `N:20260701:20260901::200,:EUR` (suspended from 1 July until
    /// 1 September 2026, executed with 200 EUR meanwhile). Positions 3 and 4 are
    /// "Aussetzen bis" and "Anzahl Aussetzungen", both written from
    /// [`end`](Self::end); reading both or neither is refused (`Malformed`,
    /// `Missing`).
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Suspension {
        /// Aussetzung jährlich wiederkehrend (`jn`, M): the suspension repeats
        /// every year.
        yearly: bool [M],
        /// Aussetzen von (`dat`, O): the first day; absent means from now on.
        from: Option<Date> [O],
        /// Aussetzen bis or Anzahl Aussetzungen (positions 3 and 4).
        end: SuspensionEnd [M],
        /// Abweichender Betrag (`btg`, C: O if "Abweichender Betrag erlaubt"
        /// (BPD) is `J`, N otherwise): the amount paid meanwhile instead of
        /// suspending.
        different_amount: Option<Btg> [O],
    }
}
