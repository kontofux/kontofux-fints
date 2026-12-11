//! Field `:61:`, the entry ([DK 8.2.2]):
//!
//! ```text
//! 2611181118 RD R 20,50 NRTI NONREF //BANKREF-0003
//! /OCMT/EUR20,50//CHGS/EUR3,00/
//! ```
//!
//! value date `YYMMDD`, optional entry date `MMDD`, debit/credit mark (`C`,
//! `D`, `RC`, `RD`), optional funds code (the third letter of the
//! currency), amount, `N` and the posting key, customer reference, `//` and
//! the bank reference; on a second line the further information with the
//! original amount and the charges.

use super::values::{self, Day};
use crate::types::{Amount, Date, Decimal};

/// What field `:61:` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Field61 {
    /// The value date; `None` if it is no day.
    pub value_date: Option<Date>,
    /// The entry date; `None` where the field has none or it is no day.
    pub booking_date: Option<Date>,
    /// The amount, negative for a debit (a reversal of a credit, `RC`, is
    /// a debit).
    pub amount: Decimal,
    pub reversal: bool,
    /// The transaction type: `N` and the posting key (`NTRF`).
    pub swift: Option<String>,
    pub customer_reference: Option<String>,
    pub bank_reference: Option<String>,
    pub original_amount: Option<Amount>,
    pub charges: Option<Amount>,
    /// What the further information says besides the two amounts.
    pub further: Option<String>,
    /// What the field deviates in, for the diagnostics.
    pub deviations: Deviations,
}

/// The deviations of a `:61:` that were read nevertheless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Deviations {
    /// A date that is no day (absent), or a day beyond the end of its
    /// month (its last day).
    pub date: bool,
    /// A `/` stands between the currency and the amount of `/OCMT/` or
    /// `/CHGS/` (`/CHGS/EUR/1,50/`, Deutsche Bank as AqBanking notes).
    pub form: bool,
    /// The amount has no decimal comma (`25` for `25,`), which SWIFT `d`
    /// makes mandatory: read as whole units, but a bank writing cents so
    /// would show amounts 100 times too high.
    pub comma: bool,
}

/// Why field `:61:` could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Problem {
    /// Value date, mark or amount are not where the field has them.
    Structure,
    /// The amount is not a number.
    Amount,
}

/// Reads field `:61:` from its lines.
pub(super) fn parse(lines: &[&str]) -> Result<Field61, Problem> {
    let first = lines.first().copied().unwrap_or("").trim_end();
    let digits = first.get(..6).filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()));
    let rest = first.get(6..).filter(|_| digits.is_some()).ok_or(Problem::Structure)?;
    let value_date = digits.and_then(values::date);
    let (entry_digits, rest) = match rest.get(..4) {
        Some(entry) if entry.bytes().all(|byte| byte.is_ascii_digit()) => (Some(entry), rest.get(4..).unwrap_or("")),
        _ => (None, rest),
    };
    let booking_date = value_date.zip(entry_digits).and_then(|((value, _), entry)| values::entry_date(entry, value));
    let flagged = |day: Option<Day>| day.is_some_and(|(_, clamped)| clamped);
    let mut deviations = Deviations {
        date: value_date.is_none()
            || (entry_digits.is_some() && booking_date.is_none())
            || flagged(value_date)
            || flagged(booking_date),
        form: false,
        comma: false,
    };
    let (debit, reversal, rest) = mark(rest).ok_or(Problem::Structure)?;
    // The funds code is a letter; the amount starts with a digit.
    let rest = rest.strip_prefix(|character: char| character.is_ascii_alphabetic()).unwrap_or(rest);
    let (amount, rest) = values::split_amount(rest);
    let (amount, without_comma) = values::amount_or_integer(amount).ok_or(Problem::Amount)?;
    let amount = if debit { amount.negated() } else { amount };
    let (swift, references) = (rest.get(..4), rest.get(4..).unwrap_or(""));
    let (customer, bank) = references.split_once("//").unwrap_or((references, ""));
    let further = further_information(lines.get(1..).unwrap_or_default());
    deviations.form = further.split_currency;
    deviations.comma = without_comma;
    Ok(Field61 {
        value_date: value_date.map(|(date, _)| date),
        booking_date: booking_date.map(|(date, _)| date),
        amount,
        reversal,
        swift: swift.map(str::to_owned),
        customer_reference: customer_reference(customer),
        bank_reference: non_empty(bank),
        original_amount: further.original,
        charges: further.charges,
        further: further.text,
        deviations,
    })
}

/// The debit/credit mark: whether the entry is a debit, whether it is a
/// reversal, and the rest of the field. In the SWIFT reading, `RC` reverses
/// a credit and is a debit, `RD` reverses a debit and is a credit (owner
/// decision; a bank that differs is a quirk of that bank).
fn mark(text: &str) -> Option<(bool, bool, &str)> {
    if let Some(rest) = text.strip_prefix("RC") {
        return Some((true, true, rest));
    }
    if let Some(rest) = text.strip_prefix("RD") {
        return Some((false, true, rest));
    }
    if let Some(rest) = text.strip_prefix('C') {
        return Some((false, false, rest));
    }
    text.strip_prefix('D').map(|rest| (true, false, rest))
}

/// The customer reference; `NONREF` says there is none, `KREF+` that it is
/// in field `:86:` ([DK 8.2.2]).
fn customer_reference(text: &str) -> Option<String> {
    non_empty(text).filter(|reference| reference != "NONREF" && reference != "KREF+")
}

fn non_empty(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The original amount and the charges of the further information, and the
/// rest of it.
#[derive(Debug, Default)]
struct Further {
    original: Option<Amount>,
    charges: Option<Amount>,
    /// What is neither, as the bank wrote it.
    text: Option<String>,
    /// Whether a `/` separated a currency from its amount.
    split_currency: bool,
}

/// The further information of `lines`. A value ends with its line at the
/// latest; of an amount on several lines the first counts.
fn further_information(lines: &[&str]) -> Further {
    let mut further = Further::default();
    let mut texts = Vec::new();
    for line in lines {
        let read = further_line(line);
        further.original = further.original.or(read.original);
        further.charges = further.charges.or(read.charges);
        further.split_currency |= read.split_currency;
        texts.extend(read.text);
    }
    further.text = non_empty(&texts.join("\n"));
    further
}

/// `/OCMT/EUR20,50/` and `/CHGS/EUR3,00/` in one line, in any order; also
/// with a `/` between currency and amount (`/CHGS/EUR/1,50/`). Values that
/// cannot be read are absent and left in the text.
fn further_line(line: &str) -> Further {
    let mut parts = line.trim().split('/');
    let mut further = Further::default();
    let mut rest: Vec<&str> = Vec::new();
    while let Some(part) = parts.next() {
        if part != "OCMT" && part != "CHGS" {
            rest.push(part);
            continue;
        }
        let value = parts.next().unwrap_or("");
        let mut money = values::money(value);
        let currency = value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase());
        if money.is_none() && currency {
            let joined = parts.clone().next().and_then(|amount| values::money(&format!("{value}{amount}")));
            if joined.is_some() {
                parts.next();
                further.split_currency = true;
                money = joined;
            }
        }
        if money.is_none() {
            rest.extend([part, value]);
        }
        if part == "OCMT" {
            further.original = money;
        } else {
            further.charges = money;
        }
    }
    let rest: Vec<&str> = rest.into_iter().filter(|part| !part.trim().is_empty()).collect();
    further.text = non_empty(&rest.join("/"));
    further
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Currency;

    fn eur(cents: i64) -> Amount {
        Amount { value: Decimal::new(cents, 2).unwrap(), currency: Currency::EUR }
    }

    #[test]
    fn the_mark_gives_sign_and_reversal_in_the_swift_reading() {
        let read = |line: &str| parse(&[line]).map(|field| (field.amount.to_minor_units(2), field.reversal));
        assert_eq!(read("2611181118C1,00NTRFNONREF"), Ok((Some(100), false)));
        assert_eq!(read("2611181118D1,00NTRFNONREF"), Ok((Some(-100), false)));
        assert_eq!(read("2611181118RC1,00NTRFNONREF"), Ok((Some(-100), true)));
        assert_eq!(read("2611181118RD1,00NTRFNONREF"), Ok((Some(100), true)));
        // The funds code after the mark.
        assert_eq!(read("2611181118CR1,00NTRFNONREF"), Ok((Some(100), false)));
        assert_eq!(read("2611181118DR1,00NTRFNONREF"), Ok((Some(-100), false)));
        assert_eq!(read("2611181118RDR1,00NTRFNONREF"), Ok((Some(100), true)));
    }

    #[test]
    fn references_and_further_information_are_read() {
        let field = parse(&["2611181118RD20,50NRTI4711//BANKREF-0003", "/OCMT/EUR20,50//CHGS/EUR3,00/"]).unwrap();
        assert_eq!(field.swift.as_deref(), Some("NRTI"));
        assert_eq!(field.customer_reference.as_deref(), Some("4711"));
        assert_eq!(field.bank_reference.as_deref(), Some("BANKREF-0003"));
        assert_eq!((field.original_amount, field.charges), (Some(eur(2_050)), Some(eur(300))));
        for none in ["2611181118C1,00NTRFNONREF", "2611181118C1,00NTRFKREF+//X", "2611181118C1,00NTRF"] {
            assert_eq!(parse(&[none]).unwrap().customer_reference, None, "{none}");
        }
    }

    #[test]
    fn the_rest_of_the_further_information_is_kept() {
        let further = |line: &str| parse(&["2611181118D1,00NTRFNONREF", line]).unwrap().further;
        assert_eq!(further("/OCMT/EUR20,50//CHGS/EUR3,00/"), None);
        assert_eq!(further("Filiale 12/3").as_deref(), Some("Filiale 12/3"));
        assert_eq!(further("/OCMT/EUR20,50/Karte 1").as_deref(), Some("Karte 1"));
        assert_eq!(further("/OCMT/viel/").as_deref(), Some("OCMT/viel"));
    }

    #[test]
    fn an_amount_ends_with_its_line_at_the_latest() {
        let read = |lines: &[&str]| {
            let field = parse(&[&["2611181118D20,50NRTINONREF"], lines].concat()).unwrap();
            (field.original_amount, field.charges, field.further)
        };
        let branch = Some("Filiale 12".to_owned());
        assert_eq!(read(&["/OCMT/EUR20,50", "Filiale 12"]), (Some(eur(2_050)), None, branch.clone()));
        assert_eq!(read(&["/OCMT/EUR20,50", "/CHGS/EUR3,00"]), (Some(eur(2_050)), Some(eur(300)), None));
        assert_eq!(read(&["Filiale 12", "/CHGS/EUR3,00/"]), (None, Some(eur(300)), branch));
        // The first one counts.
        assert_eq!(read(&["/OCMT/EUR20,50/", "/OCMT/EUR9,00/"]).0, Some(eur(2_050)));
    }

    #[test]
    fn the_entry_date_is_optional_and_completed_by_the_value_date() {
        let field = parse(&["270102D5,00NCHGNONREF"]).unwrap();
        assert_eq!(
            (field.value_date, field.booking_date, field.deviations.date),
            (Date::new(2027, 1, 2).ok(), None, false)
        );
        let field = parse(&["2701021231D5,00NCHGNONREF"]).unwrap();
        assert_eq!(field.booking_date, Date::new(2026, 12, 31).ok());
        let field = parse(&["2611321132D5,00NCHGNONREF"]).unwrap();
        assert_eq!((field.value_date, field.booking_date, field.deviations.date), (None, None, true));
    }

    #[test]
    fn a_value_date_of_30_february_is_its_last_day_and_flagged() {
        // Banks that count interest in months of 30 days write such dates.
        let field = parse(&["2602300230D5,00NCHGNONREF"]).unwrap();
        let last = Date::new(2026, 2, 28).ok();
        assert_eq!((field.value_date, field.booking_date, field.deviations.date), (last, last, true));
    }

    #[test]
    fn an_amount_without_its_comma_is_read_and_flagged() {
        // The unambiguous case is a deviation, not a lost booking.
        let field = parse(&["2611181118D25NTRFNONREF"]).unwrap();
        assert_eq!((field.amount.to_minor_units(2), field.deviations.comma), (Some(-2_500), true));
        assert_eq!(field.swift.as_deref(), Some("NTRF"));
    }

    #[test]
    fn a_slash_between_currency_and_amount_is_tolerated() {
        // Deutsche Bank's `/CHGS/EUR/1,50/`.
        let field = parse(&["2611181118D25,NTRFNONREF", "/OCMT/EUR/20,50//CHGS/EUR/1,50/"]).unwrap();
        assert_eq!((field.original_amount, field.charges), (Some(eur(2_050)), Some(eur(150))));
        assert!(field.deviations.form);
        assert!(!parse(&["2611181118D25,NTRFNONREF", "/CHGS/EUR1,50/"]).unwrap().deviations.form);
    }

    #[test]
    fn a_field_without_its_parts_is_refused() {
        assert_eq!(parse(&["2611181118D20,5,0NDDT"]), Err(Problem::Amount));
        assert_eq!(parse(&["2611181118DNDDT"]), Err(Problem::Amount));
        assert_eq!(parse(&["2611181118X1,00NDDT"]), Err(Problem::Structure));
        assert_eq!(parse(&["26111"]), Err(Problem::Structure));
        assert_eq!(parse(&[]), Err(Problem::Structure));
    }
}
