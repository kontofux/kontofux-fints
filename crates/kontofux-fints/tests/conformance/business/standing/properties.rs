//! Round-trip property of the standing order segments [ARCHITECTURE §17]:
//! generated orders, with every shape of Dauerauftragdetails and Aussetzung
//! [Messages D], decode to what was encoded, and their bytes are canonical.

use kontofux_fints::types::Date;
use kontofux_fints::v3::segment::business::OrderId;
use kontofux_fints::v3::segment::business::standing::{
    HicdbV1, HkcdeV1, StandingOrderDetails, Suspension, SuspensionEnd, TimeUnit,
};
use kontofux_fints::v3::segment::element::{Bytes, VirtualDate};

use super::{pain, vdate};
use crate::business::values::{bytes, date, eur, kti};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_round_trip, decode, encode, num};
use crate::support::wire::show;

const CASES: u64 = 64;

/// Days of the month a standing order may run on [Messages D
/// "Ausführungstage pro Monat"].
const MONTH_DAYS: [u64; 33] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 97,
    98, 99,
];

fn virtual_date(generator: &mut Generator) -> VirtualDate {
    vdate(2026 + generator.below(4) as u16, 1 + generator.below(12) as u8, 1 + generator.below(31) as u8)
}

fn real_date(generator: &mut Generator) -> Date {
    date(2026 + generator.below(4) as u16, 1 + generator.below(12) as u8, 1 + generator.below(28) as u8)
}

fn details(generator: &mut Generator) -> StandingOrderDetails {
    let (unit, rhythm, day) = if generator.one_in(2) {
        (TimeUnit::Month, 1 + generator.below(12) as u64, *generator.pick(&MONTH_DAYS))
    } else {
        (TimeUnit::Week, 1 + generator.below(52) as u64, 1 + generator.below(7) as u64)
    };
    let last = if generator.one_in(2) { Some(virtual_date(generator)) } else { None };
    StandingOrderDetails { first: virtual_date(generator), unit, rhythm: num(rhythm), day: num(day), last }
}

fn suspension(generator: &mut Generator) -> Option<Suspension> {
    if generator.one_in(2) {
        return None;
    }
    let end = if generator.one_in(2) {
        SuspensionEnd::Until(real_date(generator))
    } else {
        SuspensionEnd::Count(num(generator.below(100) as u64))
    };
    let from = if generator.one_in(2) { Some(real_date(generator)) } else { None };
    // Cents with a last digit other than zero: `wrt` has no trailing
    // fraction zeros [Formals B.4.2], so the value has one form only.
    let cents = 10 * generator.below(10_000) as i64 + 1 + generator.below(9) as i64;
    let different_amount = if generator.one_in(2) { Some(eur(cents, 2)) } else { None };
    Some(Suspension { yearly: generator.one_in(2), from, end, different_amount })
}

/// An order id of 1 to 99 characters, syntax characters frequent; no blank
/// at either end, which writing would trim [Formals B.4.1].
fn order_id(generator: &mut Generator) -> OrderId {
    let text: Vec<char> = generator.text(99).into_iter().map(char::from).collect();
    let last = text.len() - 1;
    let id: String =
        text.iter().enumerate().map(|(i, &c)| if c == ' ' && (i == 0 || i == last) { 'x' } else { c }).collect();
    an(&id)
}

/// A document of 1 to 512 bytes of any value.
fn document(generator: &mut Generator) -> Bytes {
    let mut data = generator.bytes(511);
    data.push(b'@');
    bytes(&data)
}

fn hicdb(generator: &mut Generator) -> HicdbV1 {
    let flag = |generator: &mut Generator| if generator.one_in(3) { None } else { Some(generator.one_in(2)) };
    HicdbV1 {
        account: kti(),
        descriptor: pain(),
        document: document(generator),
        order_id: if generator.one_in(4) { None } else { Some(order_id(generator)) },
        details: details(generator),
        suspension: suspension(generator),
        changeable: flag(generator),
        suspendable: flag(generator),
        deletable: flag(generator),
    }
}

#[test]
fn generated_orders_survive_encode_and_decode() {
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let listed = hicdb(&mut generator);
        let bytes = encode(&listed, 4, Some(3)).unwrap_or_else(|error| panic!("seed {seed}: {error:?}"));
        let decoded =
            decode::<HicdbV1>(&bytes).unwrap_or_else(|error| panic!("seed {seed}: {error:?} {}", show(&bytes)));
        assert_eq!(decoded.segment, listed, "seed {seed}: {}", show(&bytes));
        assert_round_trip::<HicdbV1>(&bytes);
    }
}

#[test]
fn generated_new_orders_survive_encode_and_decode() {
    for seed in 0..CASES {
        let mut generator = Generator::new(seed.wrapping_mul(7919));
        let order = HkcdeV1 {
            account: kti(),
            descriptor: pain(),
            document: document(&mut generator),
            details: details(&mut generator),
        };
        let bytes = encode(&order, 3, None).unwrap_or_else(|error| panic!("seed {seed}: {error:?}"));
        let decoded =
            decode::<HkcdeV1>(&bytes).unwrap_or_else(|error| panic!("seed {seed}: {error:?} {}", show(&bytes)));
        assert_eq!(decoded.segment, order, "seed {seed}: {}", show(&bytes));
    }
}
