//! Values shared by the business transaction tests: the account of the
//! synthetic user, a payee, amounts, dates and SEPA documents. All data are
//! synthetic; the IBANs are the well-known test IBANs.

use kontofux_fints::types::{Bic, Currency, Date, Decimal, Iban, SepaDescriptor, Time, Touchdown};
use kontofux_fints::v3::segment::element::{Bin, Bytes, Country};
use kontofux_fints::v3::segment::group::{Btg, Kik, Kti, Ktv, Ktz};

use crate::support::fixture::BANK_CODE;
use crate::support::segments::{an, kik};

/// The user's IBAN (the well-known test IBAN).
pub const IBAN: &str = "DE89370400440532013000";
/// The user's BIC (synthetic).
pub const BIC: &str = "TESTDEFFXXX";
/// The user's account number at the synthetic bank.
pub const ACCOUNT: &str = "1234567890";
/// The payee's IBAN (a widely published example IBAN).
pub const PAYEE_IBAN: &str = "DE02120300000000202051";
/// The payee's BIC (synthetic).
pub const PAYEE_BIC: &str = "PAYEDEFFXXX";
/// The pain.001 schema of the examples.
pub const PAIN_001: &str = "urn:iso:std:iso:20022:tech:xsd:pain.001.001.09";

/// An IBAN.
pub fn iban(value: &str) -> Iban {
    Iban::parse(value).unwrap()
}

/// A BIC.
pub fn bic(value: &str) -> Bic {
    Bic::parse(value).unwrap()
}

/// The user's account as `kti`: `DE89370400440532013000:TESTDEFFXXX`.
pub fn kti() -> Kti {
    Kti { iban: Some(iban(IBAN)), bic: Some(bic(BIC)), number: None, subaccount: None, bank: None }
}

/// The user's account as `ktv`: `1234567890::280:12345678`.
pub fn ktv() -> Ktv {
    Ktv { number: an(ACCOUNT), subaccount: None, bank: kik(BANK_CODE) }
}

/// The user's account as `ktz`:
/// `J:DE89370400440532013000:TESTDEFFXXX:1234567890::280:12345678`.
pub fn ktz() -> Ktz {
    Ktz {
        sepa: true,
        iban: Some(iban(IBAN)),
        bic: Some(bic(BIC)),
        number: an(ACCOUNT),
        subaccount: None,
        bank: kik(BANK_CODE),
    }
}

/// The synthetic bank: `280:12345678`.
pub fn bank() -> Kik {
    Kik { country: Country::GERMANY, code: Some(an(BANK_CODE)) }
}

/// A date.
pub fn date(year: u16, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

/// A time.
pub fn time(hour: u8, minute: u8, second: u8) -> Time {
    Time::new(hour, minute, second).unwrap()
}

/// A decimal `mantissa / 10^scale` in the canonical form of `wrt`, which
/// has no trailing fraction zeros [Formals B.4.2]: `decimal(125, 1)` is
/// `12,5`, `decimal(1500, 0)` is `1500,`.
pub fn decimal(mantissa: i64, scale: u8) -> Decimal {
    Decimal::new(mantissa, scale).unwrap()
}

/// An amount in euro: `eur(125, 1)` is `12,5:EUR`.
pub fn eur(mantissa: i64, scale: u8) -> Btg {
    Btg { value: decimal(mantissa, scale), currency: Currency::new("EUR").unwrap() }
}

/// A SEPA descriptor.
pub fn descriptor(urn: &str) -> SepaDescriptor {
    SepaDescriptor::new(urn).unwrap()
}

/// Transparent data (`bin ..`): a SEPA document or a statement.
pub fn bytes(data: &[u8]) -> Bytes {
    Bin::new(data.to_vec()).unwrap()
}

/// A touchdown point.
pub fn touchdown(value: &str) -> Touchdown {
    Touchdown::new(value).unwrap()
}

/// A synthetic stand-in for a pain.001 document (not schema-valid, never
/// real data). It holds the syntax characters `+ : ? ' @`, which travel
/// unescaped inside binary data [Formals H.1.3, H.1.4]: on the wire it is
/// `@47@<Document><Ustrd>A+B:C?D'E@F</Ustrd></Document>`.
pub const PAIN_DOCUMENT: &[u8] = b"<Document><Ustrd>A+B:C?D'E@F</Ustrd></Document>";

/// [`PAIN_DOCUMENT`] as transparent data.
pub fn pain() -> Bytes {
    bytes(PAIN_DOCUMENT)
}

/// The camt.052 schema of the examples.
pub const CAMT_052: &str = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.08";

/// Identifier, version and kind of a segment type, as in the "Format" block
/// of its specification ("Kennung", "Version", "Segmentart").
pub fn segment_row<S: kontofux_fints::v3::segment::Segment>() -> (String, u16, kontofux_fints::v3::segment::Role) {
    (S::ID.as_str().to_owned(), S::VERSION, S::ROLE)
}

/// `segment` survives encoding and decoding unchanged:
/// `decode(encode(x)) == x` [ARCHITECTURE §17]. `seed` names the generated
/// case in a failure.
pub fn assert_value_round_trip<S>(segment: &S, seed: u64)
where
    S: kontofux_fints::v3::segment::Segment + PartialEq + std::fmt::Debug,
{
    use crate::support::segments::{decode, encode};
    use crate::support::wire::show;

    let bytes = encode(segment, 3, None).unwrap_or_else(|error| panic!("seed {seed}: {error:?} for {segment:?}"));
    let decoded = decode::<S>(&bytes).unwrap_or_else(|error| panic!("seed {seed}: {error:?} for {}", show(&bytes)));
    assert!(decoded.segment == *segment, "seed {seed}: decoded differently from {}", show(&bytes));
}

/// Values built from the deterministic [`Generator`](crate::support::generate::Generator)
/// for round-trip properties: texts with the syntax characters `+ : ' ? @`,
/// binary data with arbitrary bytes, optional parts present or absent.
pub mod generated {
    use kontofux_fints::types::{Date, Touchdown};
    use kontofux_fints::v3::segment::element::{An, Bin, Bytes, Num};
    use kontofux_fints::v3::segment::group::{Kik, Kti, Ktv};

    use super::{PAYEE_BIC, PAYEE_IBAN, bank, bic, date, iban};
    use crate::support::generate::Generator;

    /// `Some(make(generator))` or `None`, each half of the time.
    pub fn optional<T>(generator: &mut Generator, make: impl FnOnce(&mut Generator) -> T) -> Option<T> {
        if generator.one_in(2) { Some(make(generator)) } else { None }
    }

    /// 1 to `max` characters of ISO 8859-1 without control characters, the
    /// syntax characters frequent. No blank at either end: values are
    /// trimmed before they are written [Formals B.4.1].
    pub fn text(generator: &mut Generator, max: usize) -> String {
        let mut bytes = generator.text(max);
        for edge in [0, bytes.len() - 1] {
            if bytes[edge] == b' ' {
                bytes[edge] = b'x';
            }
        }
        bytes.into_iter().map(char::from).collect()
    }

    /// An `an ..N` value of 1 to `N` characters.
    pub fn an<const N: usize>(generator: &mut Generator) -> An<N> {
        An::new(&text(generator, N)).unwrap()
    }

    /// A touchdown point (`an ..35`).
    pub fn touchdown(generator: &mut Generator) -> Touchdown {
        Touchdown::new(&text(generator, 35)).unwrap()
    }

    /// Maximale Anzahl Einträge: 1 to 9999 (`num ..4`, > 0).
    pub fn max_entries(generator: &mut Generator) -> Num<4> {
        Num::new(1 + generator.below(9999) as u64).unwrap()
    }

    /// 1 to `max` bytes of any value (`@0@` is avoided: whether it is a
    /// value is not specified).
    pub fn bytes(generator: &mut Generator, max: usize) -> Bytes {
        let mut data = generator.bytes(max - 1);
        data.push(generator.next_u64() as u8);
        Bin::new(data).unwrap()
    }

    /// A date in 2026.
    pub fn day(generator: &mut Generator) -> Date {
        date(2026, 1 + generator.below(12) as u8, 1 + generator.below(28) as u8)
    }

    /// A German bank, sometimes with a generated bank code.
    pub fn kik(generator: &mut Generator) -> Kik {
        if generator.one_in(2) { bank() } else { Kik { code: Some(an(generator)), ..bank() } }
    }

    /// A national account (`ktv`), with or without sub-account.
    pub fn ktv(generator: &mut Generator) -> Ktv {
        Ktv { number: an(generator), subaccount: optional(generator, an), bank: kik(generator) }
    }

    /// An international account (`kti`): IBAN and BIC, the national
    /// elements, or both [Messages B.3.2].
    pub fn kti(generator: &mut Generator) -> Kti {
        match generator.below(3) {
            0 => super::kti(),
            choice => {
                let international = choice == 2;
                Kti {
                    iban: international.then(|| iban(PAYEE_IBAN)),
                    bic: international.then(|| bic(PAYEE_BIC)),
                    number: Some(an(generator)),
                    subaccount: optional(generator, an),
                    bank: Some(kik(generator)),
                }
            }
        }
    }
}

/// The wire form of a binary data element: `@<length>@` and the bytes
/// unchanged [Formals H.1.4].
pub fn binary(data: &[u8]) -> Vec<u8> {
    [format!("@{}@", data.len()).as_bytes(), data].concat()
}
