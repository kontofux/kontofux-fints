//! [Messages C.2.1.1.1.1, C.2.1.1.1.2] Kontoumsätze/Zeitraum: HKKAZ, HIKAZ
//! and HIKAZS in versions 6 and 7. The MT 940/942 statements are
//! transparent binary data [Formals H.1.4]: never escaped, never
//! interpreted.

use kontofux_fints::v3::segment::business::statement::{
    Hikaz, HikazV6, HikazV7, Hikazs, HikazsV6, HikazsV7, Hkkaz, HkkazV6, HkkazV7, StatementParameters,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::values::generated::{self, optional};
use super::values::{assert_value_round_trip, binary, bytes, date, kti, ktv, segment_row, touchdown};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// A synthetic MT 940 of one booking day. Its purpose holds `'`, `+` and
/// `?`, which stay unescaped inside binary data.
const MT940: &[u8] = b":20:STARTUMSE\r\n:25:12345678/1234567890\r\n:28C:0\r\n:60F:C261201EUR1000,00\r\n\
:61:2612011201DR50,00NMSCNONREF\r\n:86:166?00SEPA-UEBERWEISUNG?20Miete Dez '26 + Nebenkosten\r\n\
:62F:C261201EUR950,00\r\n-";

/// A synthetic MT 942 with one pending credit.
const MT942: &[u8] = b":20:STARTUMSE\r\n:25:12345678/1234567890\r\n:28C:0\r\n:34F:EUR0,\r\n:13D:2612041200+0100\r\n\
:61:2612041204CR25,00NMSCNONREF\r\n:86:166?00GUTSCHRIFT?20Erstattung\r\n:90D:0EUR0,\r\n:90C:1EUR25,00\r\n-";

fn hkkaz7() -> HkkazV7 {
    HkkazV7 {
        account: kti(),
        all_accounts: false,
        from: Some(date(2026, 11, 1)),
        to: Some(date(2026, 11, 30)),
        max_entries: None,
        touchdown: None,
    }
}

fn hikazs(version_parameters: StatementParameters) -> HikazsV7 {
    HikazsV7 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: version_parameters,
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkkazV6>(), "HKKAZ", 6, Role::Request), // C.2.1.1.1.1
        (segment_row::<HikazV6>(), "HIKAZ", 6, Role::Response), // C.2.1.1.1.1
        (segment_row::<HikazsV6>(), "HIKAZS", 6, Role::Parameter), // C.2.1.1.1.1
        (segment_row::<HkkazV7>(), "HKKAZ", 7, Role::Request), // C.2.1.1.1.2
        (segment_row::<HikazV7>(), "HIKAZ", 7, Role::Response), // C.2.1.1.1.2
        (segment_row::<HikazsV7>(), "HIKAZS", 7, Role::Parameter), // C.2.1.1.1.2
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkkaz_version_6_example() {
    // [Formals H.2.2] "HKKAZ:3:6+1234567::280:10020030+N+20020701+20020730'"
    // with the synthetic account and bank code, and November 2026.
    let bytes = b"HKKAZ:3:6+1234567890::280:12345678+N+20261101+20261130'";
    let expected = HkkazV6 {
        account: ktv(),
        all_accounts: false,
        from: Some(date(2026, 11, 1)),
        to: Some(date(2026, 11, 30)),
        max_entries: None,
        touchdown: None,
    };
    assert_decodes(bytes, &expected);
    assert_encodes(&expected, 3, None, bytes);
}

#[test]
fn hkkaz_version_7_asks_for_a_period() {
    // [Messages C.2.1.1.1.2] Kontoverbindung international, Alle Konten, Von
    // Datum, Bis Datum, Maximale Anzahl Einträge, Aufsetzpunkt.
    let period = b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N+20261101+20261130'";
    assert_encodes(&hkkaz7(), 3, None, period);
    assert_decodes(period, &hkkaz7());
    let paged = HkkazV7 { max_entries: Some(num(50)), touchdown: Some(touchdown("TD0001")), ..hkkaz7() };
    assert_round_trip::<HkkazV7>(b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N+20261101+20261130+50+TD0001'");
    assert_encodes(&paged, 3, None, b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N+20261101+20261130+50+TD0001'");
    let everything = HkkazV7 { from: None, to: None, ..hkkaz7() };
    assert_encodes(&everything, 3, None, b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N'");
}

#[test]
fn hkkaz_table() {
    // [Messages C.2.1.1.1.2] kti M, Alle Konten jn M, Von/Bis Datum dat O,
    // Maximale Anzahl Einträge num ..4 > 0 [Formals B.6.3].
    missing::<HkkazV7>(&[
        (b"HKKAZ:3:7++N+20261101'", "account"),
        (b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX++20261101'", "all_accounts"),
    ]);
    malformed::<HkkazV7>(&[
        (b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N+20261131'", "from"),
        (b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N++2026113'", "to"),
        (b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N+++0'", "max_entries"),
    ]);
    malformed::<HkkazV6>(&[(b"HKKAZ:3:6+1234567890::280:12345678+X'", "all_accounts")]);
    let zero = HkkazV7 { max_entries: Some(num(0)), ..hkkaz7() };
    assert_encode_fails(&zero, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hikaz_carries_mt940_and_mt942_unchanged() {
    // [Messages C.2.1.1.1.2] Gebuchte Umsätze bin M (MT 940), Nicht gebuchte
    // Umsätze bin O (MT 942); [Formals H.2.2] "HIKAZ:4:6:3+@362@<MT940>+
    // @102@<MT942>'" with synthetic statements in place of the placeholders.
    let both = [b"HIKAZ:4:7:3+".as_slice(), &binary(MT940), b"+", &binary(MT942), b"'"].concat();
    let expected = HikazV7 { booked: bytes(MT940), pending: Some(bytes(MT942)) };
    assert_decodes(&both, &expected);
    assert_encodes(&expected, 4, Some(3), &both);
    let booked_only = [b"HIKAZ:4:6:3+".as_slice(), &binary(MT940), b"'"].concat();
    assert_decodes(&booked_only, &HikazV6 { booked: bytes(MT940), pending: None });
    assert_round_trip::<HikazV6>(&booked_only);
}

#[test]
fn hikaz_table() {
    // [Messages C.2.1.1.1.2] Gebuchte Umsätze M; both elements are `bin`.
    missing::<HikazV7>(&[(b"HIKAZ:4:7:3'", "booked"), (b"HIKAZ:4:7:3++@3@:20'", "booked")]);
    malformed::<HikazV7>(&[(b"HIKAZ:4:7:3+STARTUMSE'", "booked"), (b"HIKAZ:4:7:3+@3@:20+STARTUMSE'", "pending")]);
}

#[test]
fn hikazs_parameters() {
    // [Formals H.2.2] "HIKAZS:11:6:5+1+2+1+60:J:J'"; [Messages D "Parameter
    // Kontoumsätze/Zeitraum"] Speicherzeitraum, Eingabe Anzahl Einträge
    // erlaubt, Alle Konten erlaubt.
    let parameters =
        StatementParameters { retention_days: num(60), max_entries_allowed: true, all_accounts_allowed: true };
    let v6 = HikazsV6 {
        max_orders: num(1),
        min_signatures: num(2),
        security_class: SecurityClass::Authentication,
        parameters,
    };
    assert_decodes(b"HIKAZS:11:6:5+1+2+1+60:J:J'", &v6);
    let v7 =
        hikazs(StatementParameters { retention_days: num(90), max_entries_allowed: true, all_accounts_allowed: false });
    assert_encodes(&v7, 11, Some(4), b"HIKAZS:11:7:4+1+1+0+90:J:N'");
    assert_round_trip::<HikazsV7>(b"HIKAZS:11:7:4+1+1+0+90:J:N'");
}

#[test]
fn hikazs_table() {
    // [Messages D] Speicherzeitraum num ..4 > 0, both flags jn M. The older
    // example "HIKAZS:12:6:4+1+2+1+60:J'" [Formals H.2.3] lacks "Alle Konten
    // erlaubt", which the table makes mandatory.
    missing::<HikazsV6>(&[(b"HIKAZS:12:6:4+1+2+1+60:J'", "parameters"), (b"HIKAZS:12:6:4+1+2+1'", "parameters")]);
    malformed::<HikazsV7>(&[
        (b"HIKAZS:11:7:4+1+1+0+0:J:N'", "parameters"),
        (b"HIKAZS:11:7:4+1+1+0+10000:J:N'", "parameters"),
        (b"HIKAZS:11:7:4+1+1+0+90:X:N'", "parameters"),
        (b"HIKAZS:11:7:4+1+4+0+90:J:N'", "min_signatures"),
    ]);
}

#[test]
fn generated_segments_round_trip() {
    // [ARCHITECTURE §17] decode(encode(x)) == x for HKKAZ, HIKAZ and HIKAZS;
    // binary statements with arbitrary bytes.
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkkazV7 {
            account: generated::kti(generator),
            all_accounts: generator.one_in(2),
            from: optional(generator, generated::day),
            to: optional(generator, generated::day),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        let response = HikazV7 {
            booked: generated::bytes(generator, 600),
            pending: optional(generator, |generator| generated::bytes(generator, 300)),
        };
        assert_value_round_trip(&response, seed);
        let parameters = hikazs(StatementParameters {
            retention_days: num(1 + generator.below(9999) as u64),
            max_entries_allowed: generator.one_in(2),
            all_accounts_allowed: generator.one_in(2),
        });
        assert_value_round_trip(&parameters, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [ARCHITECTURE §5.1] one variant per implemented version; [Messages
    // C.2.1.1.1] versions 6 and 7, [HBCI 2.2] VII.2.1.1 version 5.
    assert_eq!((Hkkaz::ID, Hkkaz::IMPLEMENTED), (HkkazV7::ID, [5, 6, 7].as_slice()));
    assert_eq!((Hikaz::ID, Hikaz::IMPLEMENTED), (HikazV7::ID, [5, 6, 7].as_slice()));
    assert_eq!((Hikazs::ID, Hikazs::IMPLEMENTED), (HikazsV7::ID, [5, 6, 7].as_slice()));
}
