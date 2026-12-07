//! [Messages C.2.1.2.1 to C.2.1.2.3] Saldenabfrage: HKSAL, HISAL and HISALS
//! in versions 6, 7 and 8; [Messages B.4] `sdo`, [B.6] `tsp`.

use kontofux_fints::types::Currency;
use kontofux_fints::v3::segment::business::balance::{
    BalanceParameters, Hisal, HisalV6, HisalV7, HisalV8, Hisals, HisalsV6, HisalsV7, HisalsV8, Hksal, HksalV6, HksalV7,
    HksalV8,
};
use kontofux_fints::v3::segment::group::{Btg, CreditDebit, Kti, Sdo, Tsp};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::values::generated::{self, optional};
use super::values::{assert_value_round_trip, date, eur, kti, ktv, segment_row, time, touchdown};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

fn euro() -> Currency {
    Currency::new("EUR").unwrap()
}

fn sdo(sign: CreditDebit, amount: Btg, day: u8) -> Sdo {
    Sdo { sign, amount, date: date(2026, 12, day), time: None }
}

fn hksal8(account: Kti) -> HksalV8 {
    HksalV8 { account, all_accounts: false, max_entries: None, touchdown: None }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HksalV6>(), "HKSAL", 6, Role::Request),  // C.2.1.2.1
        (segment_row::<HisalV6>(), "HISAL", 6, Role::Response), // C.2.1.2.1
        (segment_row::<HisalsV6>(), "HISALS", 6, Role::Parameter), // C.2.1.2.1
        (segment_row::<HksalV7>(), "HKSAL", 7, Role::Request),  // C.2.1.2.2
        (segment_row::<HisalV7>(), "HISAL", 7, Role::Response), // C.2.1.2.2
        (segment_row::<HisalsV7>(), "HISALS", 7, Role::Parameter), // C.2.1.2.2
        (segment_row::<HksalV8>(), "HKSAL", 8, Role::Request),  // C.2.1.2.3
        (segment_row::<HisalV8>(), "HISAL", 8, Role::Response), // C.2.1.2.3
        (segment_row::<HisalsV8>(), "HISALS", 8, Role::Parameter), // C.2.1.2.3
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hksal_version_6_example() {
    // [Formals H.2.2] "HKSAL:3:6+1234567::280:10020030+N'" with the synthetic
    // account and bank code instead of 1234567 and 10020030.
    let bytes = b"HKSAL:3:6+1234567890::280:12345678+N'";
    let expected = HksalV6 { account: ktv(), all_accounts: false, max_entries: None, touchdown: None };
    assert_decodes(bytes, &expected);
    assert_encodes(&expected, 3, None, bytes);
}

#[test]
fn hksal_versions_7_and_8_name_the_account_with_kti() {
    // [Messages C.2.1.2.2, C.2.1.2.3] Kontoverbindung international, Alle
    // Konten, Maximale Anzahl Einträge, Aufsetzpunkt.
    let v7 = HksalV7 { account: kti(), all_accounts: false, max_entries: None, touchdown: None };
    assert_encodes(&v7, 3, None, b"HKSAL:3:7+DE89370400440532013000:TESTDEFFXXX+N'");
    assert_encodes(&hksal8(kti()), 3, None, b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N'");
    let limited = HksalV8 { max_entries: Some(num(10)), ..hksal8(kti()) };
    assert_decodes(b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N+10'", &limited);
    let continued = HksalV8 { all_accounts: true, touchdown: Some(touchdown("TD0001")), ..hksal8(kti()) };
    assert_decodes(b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+J++TD0001'", &continued);
    assert_round_trip::<HksalV8>(b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+J++TD0001'");
}

#[test]
fn hksal_table() {
    // [Messages C.2.1.2.3] Kontoverbindung international M, Alle Konten jn M,
    // Maximale Anzahl Einträge num ..4 > 0 [Formals B.6.3].
    missing::<HksalV8>(&[
        (b"HKSAL:3:8++N'", "account"),
        (b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX'", "all_accounts"),
    ]);
    malformed::<HksalV8>(&[
        (b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+X'", "all_accounts"),
        (b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N+0'", "max_entries"),
        (b"HKSAL:3:8+DE00370400440532013000:TESTDEFFXXX+N'", "account"),
    ]);
    malformed::<HksalV6>(&[(b"HKSAL:3:6+1234567890::280:12345678+N+0'", "max_entries")]);
    let zero = HksalV8 { max_entries: Some(num(0)), ..hksal8(kti()) };
    assert_encode_fails(&zero, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn kti_with_iban_needs_the_bic_when_writing() {
    // [Messages B.3.2] "Falls das Datenelement IBAN belegt ist, so muss auch
    // das Datenelement BIC belegt sein."
    let account = Kti { bic: None, ..kti() };
    assert_encode_fails(&hksal8(account), EncodeError::Missing { field: "account" });
}

/// [Formals H.2.2] "Saldenrückmeldung", with the synthetic account and
/// bank code and the dates moved to 2026.
const HISAL_6: &[u8] = b"HISAL:4:6:3+1234567890::280:12345678+Giro Spezial+EUR+C:1000,:EUR:20261201+\
D:500,:EUR:20261201+5000,:EUR+7138,35:EUR+1476,98:EUR++20261130:121545'";

#[test]
fn hisal_version_6_example() {
    // [Messages C.2.1.2.1] booked and pending balance, credit line,
    // available and used amount, Buchungszeitpunkt.
    let expected = HisalV6 {
        account: ktv(),
        product_name: an("Giro Spezial"),
        currency: euro(),
        booked: sdo(CreditDebit::Credit, eur(1000, 0), 1),
        pending: Some(sdo(CreditDebit::Debit, eur(500, 0), 1)),
        credit_line: Some(eur(5000, 0)),
        available: Some(eur(713835, 2)),
        used: Some(eur(147698, 2)),
        overdraft: None,
        booking_time: Some(Tsp { date: date(2026, 11, 30), time: Some(time(12, 15, 45)) }),
        due_date: None,
    };
    assert_decodes(HISAL_6, &expected);
    assert_round_trip::<HisalV6>(HISAL_6);
}

#[test]
fn hisal_version_7_reports_with_kti() {
    // [Messages C.2.1.2.2] the table of version 6 with `kti`; built from the
    // table.
    let bytes = b"HISAL:4:7:3+DE89370400440532013000:TESTDEFFXXX+Girokonto+EUR+C:1500,:EUR:20261204:120000'";
    let booked = Sdo { time: Some(time(12, 0, 0)), ..sdo(CreditDebit::Credit, eur(1500, 0), 4) };
    let expected = HisalV7 {
        account: kti(),
        product_name: an("Girokonto"),
        currency: euro(),
        booked,
        pending: None,
        credit_line: None,
        available: None,
        used: None,
        overdraft: None,
        booking_time: None,
        due_date: None,
    };
    assert_decodes(bytes, &expected);
    assert_encodes(&expected, 4, Some(3), bytes);
}

/// [Messages C.2.1.2.3] "Beispiel 3" of the balance table: booked -800,
/// credit line 500, available 0, overdraft 300; plus the seizable amount of
/// version 8.
const HISAL_8: &[u8] = b"HISAL:4:8:3+DE89370400440532013000:TESTDEFFXXX+Girokonto+EUR+D:800,:EUR:20261204\
++500,:EUR+0,:EUR++300,:EUR+++1200,:EUR'";

fn hisal8() -> HisalV8 {
    HisalV8 {
        account: kti(),
        product_name: an("Girokonto"),
        currency: euro(),
        booked: sdo(CreditDebit::Debit, eur(800, 0), 4),
        pending: None,
        credit_line: Some(eur(500, 0)),
        available: Some(eur(0, 0)),
        used: None,
        overdraft: Some(eur(300, 0)),
        booking_time: None,
        due_date: None,
        seizable: Some(eur(1200, 0)),
    }
}

#[test]
fn hisal_version_8_example_3_of_the_specification() {
    assert_decodes(HISAL_8, &hisal8());
    assert_encodes(&hisal8(), 4, Some(3), HISAL_8);
    assert_round_trip::<HisalV8>(HISAL_8);
}

#[test]
fn hisal_overdraft_only_when_nothing_is_available() {
    // [Messages C.2.1.2.3] Belegungsrichtlinien "Überziehung": "Dieses Feld
    // darf nur belegt werden, wenn der verfügbare Betrag Null ist."
    let available = HisalV8 { available: Some(eur(200, 0)), ..hisal8() };
    assert_encode_fails(&available, EncodeError::NotAllowed { field: "overdraft" });
}

#[test]
fn hisal_table() {
    // [Messages C.2.1.2.3] Kontoproduktbezeichnung an ..30 M, Kontowährung
    // cur M, Gebuchter Saldo sdo M; [B.4] Soll-Haben-Kennzeichen C, D;
    // [Formals B.4] wrt has no sign, dat is a calendar date.
    let head = "HISAL:4:8:3+DE89370400440532013000:TESTDEFFXXX";
    let case = |tail: &str| format!("{head}{tail}'").into_bytes();
    let (no_name, no_currency, no_booked) =
        (case("++EUR+C:1,:EUR:20261204"), case("+Giro++C:1,:EUR:20261204"), case("+Giro+EUR"));
    missing::<HisalV8>(&[(&no_name, "product_name"), (&no_currency, "currency"), (&no_booked, "booked")]);
    let (currency, sign) = (case("+Giro+eur+C:1,:EUR:20261204"), case("+Giro+EUR+X:1,:EUR:20261204"));
    let (negative, due) =
        (case("+Giro+EUR+C:1,:EUR:20261204++-5,:EUR"), case("+Giro+EUR+C:1,:EUR:20261204+++++++20261301"));
    let booked_date = case("+Giro+EUR+C:1,:EUR:20261232");
    malformed::<HisalV8>(&[
        (&currency, "currency"),
        (&sign, "booked"),
        (&booked_date, "booked"),
        (&negative, "credit_line"),
        (&due, "due_date"),
    ]);
    too_long::<HisalV8>(&case("+Giro Spezial mit sehr langem Namen+EUR+C:1,:EUR:20261204"));
}

#[test]
fn hisals_versions() {
    // [Formals H.2.2] "HISALS:13:6:5+1+2+1'"; [Messages C.2.1.2.2] version 7
    // without parameters; [C.2.1.2.3] version 8 with Parameter Saldenabfrage.
    let v6 = HisalsV6 { max_orders: num(1), min_signatures: num(2), security_class: SecurityClass::Authentication };
    assert_decodes(b"HISALS:13:6:5+1+2+1'", &v6);
    let v7 = HisalsV7 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_encodes(&v7, 13, Some(4), b"HISALS:13:7:4+1+1+0'");
    let v8 = HisalsV8 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: BalanceParameters { max_entries_allowed: true },
    };
    assert_decodes(b"HISALS:13:8:4+1+1+0+J'", &v8);
    assert_round_trip::<HisalsV8>(b"HISALS:13:8:4+1+1+0+J'");
    missing::<HisalsV8>(&[(b"HISALS:13:8:4+1+1+0'", "parameters"), (b"HISALS:13:8:4+1++0+J'", "min_signatures")]);
    malformed::<HisalsV8>(&[(b"HISALS:13:8:4+1+1+0+X'", "parameters"), (b"HISALS:13:8:4+1+4+0+J'", "min_signatures")]);
}

fn generated_amount(generator: &mut Generator) -> Btg {
    let (mut mantissa, mut scale) = (generator.below(100_000_000) as i64, generator.below(3) as u8);
    while scale > 0 && mantissa % 10 == 0 {
        mantissa /= 10;
        scale -= 1;
    }
    eur(mantissa, scale)
}

fn generated_sdo(generator: &mut Generator) -> Sdo {
    Sdo {
        sign: *generator.pick(&[CreditDebit::Credit, CreditDebit::Debit]),
        amount: generated_amount(generator),
        date: generated::day(generator),
        time: optional(generator, |generator| time(generator.below(24) as u8, generator.below(60) as u8, 0)),
    }
}

fn generated_hisal(generator: &mut Generator) -> HisalV8 {
    let available =
        optional(generator, |generator| if generator.one_in(2) { eur(0, 0) } else { generated_amount(generator) });
    let nothing_available = available == Some(eur(0, 0));
    HisalV8 {
        account: generated::kti(generator),
        product_name: generated::an(generator),
        currency: euro(),
        booked: generated_sdo(generator),
        pending: optional(generator, generated_sdo),
        credit_line: optional(generator, generated_amount),
        available,
        used: optional(generator, generated_amount),
        overdraft: if nothing_available { optional(generator, generated_amount) } else { None },
        booking_time: optional(generator, |generator| Tsp { date: generated::day(generator), time: None }),
        due_date: optional(generator, generated::day),
        seizable: optional(generator, generated_amount),
    }
}

#[test]
fn generated_segments_round_trip() {
    // [ARCHITECTURE §17] decode(encode(x)) == x for HKSAL and HISAL.
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HksalV8 {
            account: generated::kti(generator),
            all_accounts: generator.one_in(2),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        assert_value_round_trip(&generated_hisal(generator), seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [ARCHITECTURE §5.1] one variant per implemented version.
    // [HBCI 2.2] VII.2.2 version 5 ([`super::older`]).
    assert_eq!((Hksal::ID, Hksal::IMPLEMENTED), (HksalV8::ID, [5, 6, 7, 8].as_slice()));
    assert_eq!((Hisal::ID, Hisal::IMPLEMENTED), (HisalV8::ID, [5, 6, 7, 8].as_slice()));
    assert_eq!((Hisals::ID, Hisals::IMPLEMENTED), (HisalsV8::ID, [5, 6, 7, 8].as_slice()));
}

#[test]
fn hisal_amounts_are_read_with_their_comma_and_any_number_of_places() {
    // [Formals B.4.1] float: a mandatory comma, trailing fraction zeros cut
    // by the writer (and read as the same value), a leading zero below 1;
    // [Formals B.4.2] wrt ..15; [Messages B.4] sdo with its sign C/D.
    let table: [(&str, i64, u8); 11] = [
        ("0,", 0, 0),
        ("0,01", 1, 2),
        ("0,1", 1, 1),
        ("0,10", 1, 1),
        ("1,", 1, 0),
        ("1,00", 1, 0),
        ("12,5", 125, 1),
        ("12,50", 125, 1),
        ("1234,56", 123_456, 2),
        ("999999999,99", 99_999_999_999, 2),
        ("999999999999,99", 99_999_999_999_999, 2),
    ];
    for (wire, mantissa, scale) in table {
        for (sign, expected_sign) in [("C", CreditDebit::Credit), ("D", CreditDebit::Debit)] {
            let bytes =
                format!("HISAL:4:6:3+1234567890::280:12345678+Giro+EUR+{sign}:{wire}:EUR:20261201++{wire}:EUR'");
            let expected = HisalV6 {
                account: ktv(),
                product_name: an("Giro"),
                currency: euro(),
                booked: sdo(expected_sign, eur(mantissa, scale), 1),
                pending: None,
                credit_line: Some(eur(mantissa, scale)),
                available: None,
                used: None,
                overdraft: None,
                booking_time: None,
                due_date: None,
            };
            assert_decodes(bytes.as_bytes(), &expected);
        }
    }
}
