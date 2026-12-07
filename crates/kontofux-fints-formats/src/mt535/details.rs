//! The structured free texts of an MT 535: `:70E::HOLD//` of a position and
//! `:70C::SUBB//` of a sub-balance [Datenformate C.4, "Strukturierte
//! Belegung des Feldes :70E:" and "… :70C:"].
//!
//! "Jede Zeile beginnt mit einer Ziffer, die die Zeilennummer angibt. Die
//! Felder sind jeweils durch „+“ zu trennen": an empty part is an absent
//! value, and parts left out at the end of a line are absent as well.

use crate::diag::DiagnosticKind;
use crate::mt5xx::values::date;
use crate::mt5xx::{Context, Item};
use crate::securities::{ContractDetails, ContractKind, CustodyType, PositionDetails, SubBalanceDetails};
use crate::swift::values::amount;
use crate::types::{Currency, Date, Decimal};

/// The lines 1 to 4 of a structured field, by their line number.
///
/// A line that does not begin with the number 1 to 4, or whose number an
/// earlier line already had, is not used, and not reported: the example of
/// [Datenformate C.4] itself has such lines (`:70C::SUBB//98765432109876543210`,
/// `:70C::SUBB//12345678901234567890` followed by `1`), so they are what
/// banks may send, and what they mean is not defined.
fn numbered<'a>(item: &Item<'_, 'a>) -> [Option<&'a str>; 4] {
    let mut lines = [None; 4];
    for line in item.lines() {
        let number = line.chars().next().and_then(|digit| digit.to_digit(10));
        if let Some(slot) = number.and_then(|number| lines.get_mut(usize::try_from(number).ok()?.checked_sub(1)?)) {
            *slot = slot.or(line.get(1..));
        }
    }
    lines
}

/// The parts of a line separated by `+`; an empty or blank part is `None`.
fn parts(line: Option<&str>) -> impl Iterator<Item = Option<&str>> {
    line.into_iter()
        .flat_map(|line| line.split('+'))
        .map(|part| Some(part.trim()).filter(|part| !part.is_empty()))
        .chain(std::iter::repeat(None))
}

/// Reads the parts of one structured field, reporting each value that is
/// not of its format at the field.
struct Parts<'i, 'f, 'a, 'c, 'r> {
    item: &'i Item<'f, 'a>,
    cx: &'c mut Context<'r>,
}

impl Parts<'_, '_, '_, '_, '_> {
    fn text(part: Option<&str>) -> Option<String> {
        part.map(str::to_owned)
    }

    fn report<T>(&mut self, part: Option<&str>, value: Option<T>, kind: DiagnosticKind) -> Option<T> {
        if part.is_some() && value.is_none() {
            self.cx.report_at(kind, self.item);
        }
        value
    }

    fn date(&mut self, part: Option<&str>) -> Option<Date> {
        let value = part.and_then(date);
        self.report(part, value, DiagnosticKind::InvalidDate)
    }

    fn number(&mut self, part: Option<&str>) -> Option<Decimal> {
        let value = part.and_then(amount);
        self.report(part, value, DiagnosticKind::InvalidAmount)
    }

    fn currency(&mut self, part: Option<&str>) -> Option<Currency> {
        let value = part.and_then(|code| Currency::new(code).ok());
        self.report(part, value, DiagnosticKind::UnknownCode)
    }

    fn code<T>(&mut self, part: Option<&str>, read: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        let value = part.and_then(read);
        self.report(part, value, DiagnosticKind::UnknownCode)
    }
}

/// `:70E::HOLD//`: line 1 about the security, line 2 about the holding,
/// lines 3 and 4 about a futures or options contract.
pub(super) fn position(item: &Item<'_, '_>, cx: &mut Context<'_>) -> PositionDetails {
    let [first, second, third, fourth] = numbered(item);
    let mut parts_of = Parts { item, cx };
    let mut one = parts(first);
    let mut two = parts(second);
    let mut details = PositionDetails {
        currency_or_kind: Parts::text(one.next().flatten()),
        security_type: Parts::text(one.next().flatten()),
        industry: Parts::text(one.next().flatten()),
        issuer_country: Parts::text(one.next().flatten()),
        purchase_date: parts_of.date(one.next().flatten()),
        maturity: parts_of.date(one.next().flatten()),
        cost_price: parts_of.number(two.next().flatten()),
        cost_price_currency: parts_of.currency(two.next().flatten()),
        interest_rate: parts_of.number(two.next().flatten()),
        contract: None,
    };
    if third.is_some() || fourth.is_some() {
        details.contract = Some(contract(third, fourth, &mut parts_of));
    }
    details
}

/// Lines 3 and 4 of `:70E:`.
fn contract(third: Option<&str>, fourth: Option<&str>, parts_of: &mut Parts<'_, '_, '_, '_, '_>) -> ContractDetails {
    let mut three = parts(third);
    let mut four = parts(fourth);
    ContractDetails {
        kind: parts_of.code(three.next().flatten(), |code| match code {
            "C" => Some(ContractKind::Call),
            "P" => Some(ContractKind::Put),
            "F" => Some(ContractKind::Future),
            _ => None,
        }),
        expiry: parts_of.code(three.next().flatten(), year_month),
        version: parts_of.code(three.next().flatten(), |digits| digits.parse().ok()),
        contract_size: parts_of.code(three.next().flatten(), |digits| digits.parse().ok()),
        symbol: Parts::text(three.next().flatten()),
        underlying_wkn: Parts::text(three.next().flatten()),
        underlying_isin: Parts::text(four.next().flatten()),
        strike: parts_of.number(four.next().flatten()),
        strike_currency: parts_of.currency(four.next().flatten()),
    }
}

/// `JJJJMM`.
fn year_month(text: &str) -> Option<(u16, u8)> {
    if text.len() != 6 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year = text.get(..4)?.parse().ok()?;
    let month = text.get(4..)?.parse().ok().filter(|month| (1..=12).contains(month))?;
    Some((year, month))
}

/// `:70C::SUBB//`: line 1 the depot key, line 2 custody, location and the
/// end of a block, lines 3 and 4 the bank's notes.
pub(super) fn sub_balance(item: &Item<'_, '_>, cx: &mut Context<'_>) -> SubBalanceDetails {
    let [first, second, third, fourth] = numbered(item);
    let mut parts_of = Parts { item, cx };
    let mut two = parts(second);
    SubBalanceDetails {
        depot_key: first.map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned),
        custody: parts_of.code(two.next().flatten(), |code| match code {
            "1" => Some(CustodyType::CollectiveSafeCustody),
            "2" => Some(CustodyType::IndividualSafeCustody),
            "3" => Some(CustodyType::BankCollectiveCustody),
            "4" => Some(CustodyType::SecuritiesAccount),
            "9" => Some(CustodyType::Other),
            _ => None,
        }),
        location: Parts::text(two.next().flatten()),
        blocked_until: parts_of.date(two.next().flatten()),
        notes: [third, fourth]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(str::to_owned)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_year_and_month_has_six_digits() {
        assert_eq!(year_month("200010"), Some((2000, 10)));
        for invalid in ["200013", "20001", "2000100", "2000x0"] {
            assert_eq!(year_month(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn parts_are_separated_by_plus_and_empty_ones_are_absent() {
        let read: Vec<_> = parts(Some("99,75++6,25")).take(4).collect();
        assert_eq!(read, [Some("99,75"), None, Some("6,25"), None]);
        assert_eq!(parts(None).next(), Some(None));
    }
}
