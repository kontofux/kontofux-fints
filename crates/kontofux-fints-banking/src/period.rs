//! Which transactions to fetch.

use kontofux_fints::types::Date;

/// Which transactions to fetch.
///
/// How far back a bank goes without strong customer authentication is the
/// bank's decision (commonly 90 days); asking for more can end in a
/// challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Period {
    from: Option<Date>,
    to: Option<Date>,
    /// The end is asked for also where it is not in the past.
    named_end: bool,
}

impl Period {
    /// Everything the bank has.
    pub fn all() -> Self {
        Self::default()
    }

    /// From `date` until today.
    pub fn since(date: Date) -> Self {
        Self { from: Some(date), ..Self::default() }
    }

    /// From `from` to `to`, both included.
    pub fn between(from: Date, to: Date) -> Self {
        Self { from: Some(from), to: Some(to), named_end: false }
    }

    /// From `from` to `to`, both included, where `to` may lie in the
    /// future: transactions ask the bank for exactly this end, which
    /// [`Period::within`] otherwise leaves open.
    ///
    /// It is meant for a separate, second question, beside the one with an
    /// open end. Some banks show transactions in their own applications that
    /// are not booked yet and dated to the next bank day, but do not send
    /// them for an open end. Whether such a bank sends them when the end is
    /// named is **not known**: the specification only says that the end may
    /// be left out [Messages C.2.1.1.1.2, C.2.3.1.1.1]. Banks may also refuse
    /// an end in the future (9210) or warn about it (3010). A refusal is the
    /// error of this one call; the dialog stays open unless the bank ends it.
    ///
    /// An end of today can cut off what the bank dates on the next business
    /// day. What the answer names as pending is never all there is
    /// ([`Transactions::pending_is_complete`](crate::Transactions::pending_is_complete)).
    ///
    /// # Examples
    ///
    /// ```
    /// use kontofux_fints_banking::{Date, Period};
    ///
    /// let (today, monday) = (Date::new(2026, 1, 2)?, Date::new(2026, 1, 5)?);
    /// let named = Period::through(today, monday);
    /// assert_eq!(named.within(today, None).to(), Some(monday));
    /// assert_eq!(Period::between(today, monday).within(today, None).to(), None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn through(from: Date, to: Date) -> Self {
        Self { from: Some(from), to: Some(to), named_end: true }
    }

    /// The first day, if the period has one.
    pub fn from(&self) -> Option<Date> {
        self.from
    }

    /// The last day, if the period has one.
    pub fn to(&self) -> Option<Date> {
        self.to
    }

    /// The period as asked of a bank that keeps `retention_days` of
    /// transactions ("Speicherzeitraum"), today being `today`:
    ///
    /// - a start before the bank's first day, or no start, becomes that
    ///   day: an older start is answered partially (Consorsbank 3997) or
    ///   refused (Deutsche Bank 9210 "Abrufzeitraum außerhalb des
    ///   unterstützten Bereichs"), and Sparkassen refuse an open start with
    ///   9010;
    /// - an end of today or later is left open: an explicit "today" cuts
    ///   off what a bank already dates on the next business day, and
    ///   comdirect warns about any end date (3010). Only the end of
    ///   [`Period::through`] is kept.
    ///
    /// The bank's first day is the oldest of `retention_days` days ending
    /// today, today included: one day later than "today minus the days",
    /// which a bank that counts today refuses. Without a
    /// retention period, or with 0 (no period stated), the start stays as
    /// it is.
    pub fn within(self, today: Date, retention_days: Option<u16>) -> Self {
        let first = retention_days
            .filter(|days| *days > 0)
            .and_then(|days| today.checked_add_days(1_i64.checked_sub(i64::from(days))?));
        let from = match (self.from, first) {
            (Some(from), Some(first)) => Some(from.max(first)),
            (None, first) => first,
            (from, None) => from,
        };
        let to = self.to.filter(|to| self.named_end || *to < today);
        Self { from, to, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_is_kept_within_the_banks_retention_and_ends_open() {
        let date = |month, day| Date::new(2026, month, day).unwrap();
        let today = date(12, 6);
        let within = |period: Period| period.within(today, Some(90));
        assert_eq!(within(Period::all()), Period::since(date(9, 8)), "90 days, today included");
        assert_eq!(within(Period::since(date(1, 1))), Period::since(date(9, 8)));
        assert_eq!(within(Period::since(date(11, 1))), Period::since(date(11, 1)));
        assert_eq!(within(Period::between(date(11, 1), today)), Period::since(date(11, 1)));
        assert_eq!(within(Period::between(date(11, 1), date(11, 30))), Period::between(date(11, 1), date(11, 30)));
        assert_eq!(Period::since(date(1, 1)).within(today, None), Period::since(date(1, 1)));
        assert_eq!(Period::since(date(1, 1)).within(today, Some(0)), Period::since(date(1, 1)), "0 states no period");
    }

    #[test]
    fn only_a_named_end_is_kept_from_today_on() {
        let date = |month, day| Date::new(2026, month, day).unwrap();
        let today = date(12, 6);
        for end in [today, date(12, 7), date(12, 31)] {
            let open = Period::between(date(1, 1), end).within(today, Some(90));
            assert_eq!((open.from(), open.to()), (Some(date(9, 8)), None));
            let named = Period::through(date(1, 1), end).within(today, Some(90));
            assert_eq!(named, Period::through(date(9, 8), end), "the start is kept within the retention all the same");
        }
        let past = Period::through(date(11, 1), date(11, 30));
        assert_eq!((past.within(today, Some(90)), past.to()), (past, Some(date(11, 30))));
    }
}
