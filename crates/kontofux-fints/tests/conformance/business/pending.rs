//! [Messages C.2.1.1.5] Vormerkposten anfordern: HKVMK, HIVMK and HIVMKS in
//! version 1. The MT 942 is transparent binary data [Formals H.1.4]: never
//! escaped, never interpreted.

use kontofux_fints::v3::segment::business::pending::{
    Hivmk, HivmkV1, Hivmks, HivmksV1, Hkvmk, HkvmkV1, PendingItemsParameters,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::values::generated::{self, optional};
use super::values::{assert_value_round_trip, binary, bytes, ktv, segment_row, touchdown};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// A synthetic MT 942 with one pending debit. Its purpose holds `'`, `+`
/// and `?`, which stay unescaped inside binary data.
const MT942: &[u8] = b"\r\n:20:STARTDISPE\r\n:25:12345678/1234567890\r\n:28C:0\r\n:34F:EURD25,\r\n\
:13D:2612041200+0100\r\n:61:2612041204D25,00NMSCNONREF\r\n:86:106?00KARTENZAHLUNG?20Bei Oma's + Opa\r\n-";

fn hkvmk() -> HkvmkV1 {
    HkvmkV1 { account: ktv(), all_accounts: false, max_entries: None, touchdown: None }
}

fn hivmks(max_entries_allowed: bool, all_accounts_allowed: bool) -> HivmksV1 {
    HivmksV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: PendingItemsParameters { max_entries_allowed, all_accounts_allowed },
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkvmkV1>(), "HKVMK", 1, Role::Request),
        (segment_row::<HivmkV1>(), "HIVMK", 1, Role::Response),
        (segment_row::<HivmksV1>(), "HIVMKS", 1, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkvmk_asks_for_one_account() {
    // [Messages C.2.1.1.5] Kontoverbindung Auftraggeber ktv M, Alle Konten
    // jn M, Maximale Anzahl Einträge num ..4 C, Aufsetzpunkt an ..35 C.
    let one = b"HKVMK:3:1+1234567890::280:12345678+N'";
    assert_encodes(&hkvmk(), 3, None, one);
    assert_decodes(one, &hkvmk());
    let next = HkvmkV1 { touchdown: Some(touchdown("TD0001")), ..hkvmk() };
    assert_encodes(&next, 3, None, b"HKVMK:3:1+1234567890::280:12345678+N++TD0001'");
    assert_round_trip::<HkvmkV1>(b"HKVMK:3:1+1234567890::280:12345678+N+50+TD0001'");
    // "Falls unter einer Kontonummer verschiedene Währungskonten geführt
    // werden": the currency as Unterkontomerkmal.
    assert_round_trip::<HkvmkV1>(b"HKVMK:3:1+1234567890:USD:280:12345678+N'");
}

#[test]
fn hkvmk_table() {
    missing::<HkvmkV1>(&[(b"HKVMK:3:1++N'", "account"), (b"HKVMK:3:1+1234567890::280:12345678'", "all_accounts")]);
    malformed::<HkvmkV1>(&[
        (b"HKVMK:3:1+1234567890::280:12345678+X'", "all_accounts"),
        (b"HKVMK:3:1+1234567890::280:12345678+N+0'", "max_entries"),
    ]);
    too_long::<HkvmkV1>(format!("HKVMK:3:1+1234567890::280:12345678+N++{}'", "T".repeat(36)).as_bytes());
    let zero = HkvmkV1 { max_entries: Some(num(0)), ..hkvmk() };
    assert_encode_fails(&zero, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hivmk_carries_the_mt942_unchanged() {
    // [Messages C.2.1.1.5] Nicht gebuchte Umsätze bin M: MT 942.
    let wire = [b"HIVMK:4:1:3+".as_slice(), &binary(MT942), b"'"].concat();
    let expected = HivmkV1 { pending: bytes(MT942) };
    assert_decodes(&wire, &expected);
    assert_encodes(&expected, 4, Some(3), &wire);
    missing::<HivmkV1>(&[(b"HIVMK:4:1:3'", "pending"), (b"HIVMK:4:1:3+'", "pending")]);
    malformed::<HivmkV1>(&[(b"HIVMK:4:1:3+STARTDISPE'", "pending")]);
}

#[test]
fn hivmks_parameters() {
    // [Messages D "Parameter Vormerkposten anfordern"] Eingabe Anzahl
    // Einträge erlaubt, Alle Konten erlaubt, both jn M.
    assert_encodes(&hivmks(true, false), 11, Some(4), b"HIVMKS:11:1:4+1+1+0+J:N'");
    assert_decodes(b"HIVMKS:11:1:4+1+1+0+J:N'", &hivmks(true, false));
    missing::<HivmksV1>(&[(b"HIVMKS:11:1:4+1+1+0'", "parameters"), (b"HIVMKS:11:1:4+1+1+0+J'", "parameters")]);
    malformed::<HivmksV1>(&[
        (b"HIVMKS:11:1:4+1+1+0+X:N'", "parameters"),
        (b"HIVMKS:11:1:4+1+4+0+J:N'", "min_signatures"),
    ]);
}

#[test]
fn a_trace_never_shows_the_content() {
    // [ARCHITECTURE §15.3] the content is personal data, as that of HIKAZ.
    let filled = format!("{:?}", HivmkV1 { pending: bytes(MT942) });
    for content in ["Oma", "KARTENZAHLUNG", "1234567890", "25,00"] {
        assert!(!filled.contains(content), "{filled}");
    }
    let request = format!("{:?}", hkvmk());
    assert!(!request.contains("1234567890"), "{request}");
}

#[test]
fn generated_segments_round_trip() {
    // [ARCHITECTURE §17] decode(encode(x)) == x; binary documents with
    // arbitrary bytes.
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkvmkV1 {
            account: generated::ktv(generator),
            all_accounts: generator.one_in(2),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        assert_value_round_trip(&HivmkV1 { pending: generated::bytes(generator, 600) }, seed);
        assert_value_round_trip(&hivmks(generator.one_in(2), generator.one_in(2)), seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E] "446 Vormerkposten anfordern" to 448: version 1.
    assert_eq!((Hkvmk::ID, Hkvmk::IMPLEMENTED), (HkvmkV1::ID, [1].as_slice()));
    assert_eq!((Hivmk::ID, Hivmk::IMPLEMENTED), (HivmkV1::ID, [1].as_slice()));
    assert_eq!((Hivmks::ID, Hivmks::IMPLEMENTED), (HivmksV1::ID, [1].as_slice()));
}
