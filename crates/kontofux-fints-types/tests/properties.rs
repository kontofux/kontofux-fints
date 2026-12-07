//! Property tests over many generated values: text forms read back to the
//! same value, arithmetic agrees with wide integer arithmetic and refuses to
//! overflow, and equality, ordering and hashing agree with each other.
//!
//! The generator is a fixed xorshift sequence, so the tests are
//! deterministic and need no dependency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use kontofux_fints_types::{Date, Decimal, Iban, Time, Timestamp};

const CASES: usize = 20_000;

/// A deterministic pseudo-random sequence (xorshift64).
struct Values(u64);

impl Values {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    /// A decimal with a mantissa of any magnitude (small ones often) and
    /// any scale.
    fn decimal(&mut self) -> Decimal {
        let shift = self.below(64);
        let mantissa = i64::from_ne_bytes(self.next().to_ne_bytes()) >> shift;
        let mantissa = if mantissa == i64::MIN { 0 } else { mantissa };
        let scale = u8::try_from(self.below(u64::from(Decimal::MAX_SCALE) + 1)).unwrap();
        Decimal::new(mantissa, scale).unwrap()
    }

    fn date(&mut self) -> Date {
        let year = u16::try_from(1 + self.below(9999)).unwrap();
        let month = u8::try_from(1 + self.below(12)).unwrap();
        let day = u8::try_from(1 + self.below(31)).unwrap();
        Date::new(year, month, day).or_else(|_| Date::new(year, month, 28)).unwrap()
    }
}

/// The value of `decimal` times `10^18`, exactly.
fn wide(decimal: Decimal) -> i128 {
    i128::from(decimal.mantissa()) * 10i128.pow(u32::from(Decimal::MAX_SCALE - decimal.scale()))
}

fn hash_of(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn decimals_read_back_from_their_text_with_the_same_form() {
    let mut values = Values::new(0x9E37_79B9_7F4A_7C15);
    for _ in 0..CASES {
        let value = values.decimal();
        let read = Decimal::parse(&value.to_string()).unwrap();
        assert_eq!((read.mantissa(), read.scale()), (value.mantissa(), value.scale()), "{value}");
    }
}

#[test]
fn decimal_arithmetic_agrees_with_wide_integers_or_refuses() {
    let mut values = Values::new(0xD1B5_4A32_D192_ED03);
    for _ in 0..CASES {
        let (left, right) = (values.decimal(), values.decimal());
        let scale = left.scale().max(right.scale());
        let factor = |value: Decimal| 10i128.pow(u32::from(scale - value.scale()));
        let exact = i128::from(left.mantissa()) * factor(left) + i128::from(right.mantissa()) * factor(right);
        let fits = i64::try_from(exact).is_ok_and(|exact| exact != i64::MIN);
        match left.checked_add(right) {
            Some(sum) => {
                assert!(fits, "{left} + {right}");
                assert_eq!((i128::from(sum.mantissa()), sum.scale()), (exact, scale), "{left} + {right}");
            }
            None => assert!(!fits, "{left} + {right} was refused although it fits"),
        }
        assert_eq!(left.checked_sub(right), left.checked_add(right.negated()));
        assert_eq!(left.negated().negated(), left);
    }
}

#[test]
fn decimal_equality_ordering_and_hashing_are_numeric_and_consistent() {
    let mut values = Values::new(0x2545_F491_4F6C_DD1D);
    for _ in 0..CASES {
        let (left, right) = (values.decimal(), values.decimal());
        assert_eq!(left.cmp(&right), wide(left).cmp(&wide(right)), "{left} <=> {right}");
        assert_eq!(left == right, left.cmp(&right) == Ordering::Equal);
        let normalized = left.normalized();
        assert_eq!(normalized, left);
        assert_eq!(hash_of(&normalized), hash_of(&left), "{left}");
        if let Some(rescaled) = left.rescale(Decimal::MAX_SCALE) {
            assert_eq!(rescaled, left);
            assert_eq!(hash_of(&rescaled), hash_of(&left), "{left}");
        }
    }
}

#[test]
fn dates_and_timestamps_read_back_and_count_days_consistently() {
    let mut values = Values::new(0x0123_4567_89AB_CDEF);
    for _ in 0..CASES {
        let date = values.date();
        assert_eq!(Date::parse(&date.to_string()), Ok(date));
        let days = i64::try_from(values.below(800_000)).unwrap() - 400_000;
        match date.checked_add_days(days) {
            Some(later) => {
                assert_eq!(date.days_until(later), days, "{date} + {days}");
                assert_eq!(later.checked_add_days(-days), Some(date));
                assert_eq!(later > date, days > 0);
            }
            None => {
                let (first, last) = (Date::new(1, 1, 1).unwrap(), Date::new(9999, 12, 31).unwrap());
                assert!(days > date.days_until(last) || days < date.days_until(first), "{date} + {days}");
            }
        }
        let time = Time::new(
            u8::try_from(values.below(24)).unwrap(),
            u8::try_from(values.below(60)).unwrap(),
            u8::try_from(values.below(60)).unwrap(),
        )
        .unwrap();
        let stamp = Timestamp::new(date, time);
        assert_eq!(Timestamp::parse(&stamp.to_string()), Ok(stamp));
    }
}

#[test]
fn ibans_read_back_from_both_forms_and_one_changed_digit_is_caught() {
    let mut values = Values::new(0xA076_1D64_78BD_642F);
    for _ in 0..CASES / 10 {
        let bban = format!("{:018}", values.below(10u64.pow(18)));
        let iban = (2..=98)
            .map(|check| format!("DE{check:02}{bban}"))
            .find_map(|text| Iban::parse(&text).ok())
            .expect("every BBAN has check digits");
        assert_eq!(Iban::parse(&iban.to_print_form()), Ok(iban.clone()));
        assert_eq!(Iban::parse(&iban.as_str().to_lowercase()), Ok(iban.clone()));
        let position = 4 + usize::try_from(values.below(18)).unwrap();
        let mut changed = iban.as_str().as_bytes().to_vec();
        changed[position] = b'0' + (changed[position] - b'0' + 1) % 10;
        assert!(Iban::parse(std::str::from_utf8(&changed).unwrap()).is_err(), "{}", iban.as_str());
    }
}
