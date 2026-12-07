//! [Messages C.4.3.2] Depotumsätze: HKWDU, HIWDU and HIWDUS in version 5,
//! with "Wertpapierreferenz" (DEG version 2) and "Parameter Depotumsätze"
//! (DEG version 1) [Messages D].

use kontofux_fints::v3::segment::business::securities::turnovers::{
    DepotTurnoverParameters, Hiwdu, HiwduV5, Hiwdus, HiwdusV5, Hkwdu, HkwduV5,
};
use kontofux_fints::v3::segment::business::securities::{ReferenceKind, SecurityReference};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{Family, Role, Segment};

use super::{MT536, depot};
use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, binary, bytes, date, segment_row, touchdown};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

fn hkwdu() -> HkwduV5 {
    HkwduV5 {
        depot: depot(),
        all_depots: false,
        security: None,
        from: Some(date(2026, 11, 1)),
        to: Some(date(2026, 11, 30)),
        max_entries: None,
        touchdown: None,
    }
}

fn isin() -> SecurityReference {
    SecurityReference { kind: ReferenceKind::Isin, code: an("DE000TEST001") }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkwduV5>(), "HKWDU", 5, Role::Request),
        (segment_row::<HiwduV5>(), "HIWDU", 5, Role::Response),
        (segment_row::<HiwdusV5>(), "HIWDUS", 5, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkwdu_asks_for_a_period() {
    // [Messages C.4.3.2] Depot ktv M, Alle Depots jn M, Wertpapierreferenz
    // O, Zeitraum von, Zeitraum bis dat O, Maximale Anzahl Einträge O,
    // Aufsetzpunkt C.
    let bytes = b"HKWDU:3:5+9900000001::280:12345678+N++20261101+20261130'";
    assert_encodes(&hkwdu(), 3, None, bytes);
    assert_decodes(bytes, &hkwdu());
}

#[test]
fn hkwdu_names_one_security_by_its_reference() {
    // [Messages D "Wertpapierreferenz"] Referenzart code 1 (1 ISIN, 2 WKN,
    // 3 bank, 4 index), Wertpapiercode an ..30.
    let one = HkwduV5 { security: Some(isin()), ..hkwdu() };
    let bytes = b"HKWDU:3:5+9900000001::280:12345678+N+1:DE000TEST001+20261101+20261130'";
    assert_encodes(&one, 3, None, bytes);
    assert_decodes(bytes, &one);
    let paged =
        HkwduV5 { all_depots: true, max_entries: Some(num(100)), touchdown: Some(touchdown("WDU-2")), ..hkwdu() };
    assert_round_trip::<HkwduV5>(b"HKWDU:3:5+9900000001::280:12345678+J++20261101+20261130+100+WDU-2'");
    assert_encodes(&paged, 3, None, b"HKWDU:3:5+9900000001::280:12345678+J++20261101+20261130+100+WDU-2'");
}

#[test]
fn hkwdu_table() {
    missing::<HkwduV5>(&[
        (b"HKWDU:3:5'", "depot"),
        (b"HKWDU:3:5+9900000001::280:12345678'", "all_depots"),
        (b"HKWDU:3:5+9900000001::280:12345678+N+1'", "security"),
    ]);
    malformed::<HkwduV5>(&[
        (b"HKWDU:3:5+9900000001::280:12345678+N+5:DE000TEST001'", "security"),
        (b"HKWDU:3:5+9900000001::280:12345678+N++20261131'", "from"),
        (b"HKWDU:3:5+9900000001::280:12345678+N++++0'", "max_entries"),
    ]);
}

#[test]
fn hiwdu_carries_mt536_unchanged() {
    // [Messages C.4.3.2] Umsatzauskunft bin M: MT 536.
    let wire = [b"HIWDU:4:5:3+".as_slice(), &binary(MT536), b"'"].concat();
    let expected = HiwduV5 { turnovers: bytes(MT536) };
    assert_decodes(&wire, &expected);
    assert_encodes(&expected, 4, Some(3), &wire);
    missing::<HiwduV5>(&[(b"HIWDU:4:5:3'", "turnovers")]);
}

#[test]
fn hiwdus_names_the_retention_period() {
    // [Messages D "Parameter Depotumsätze"] Speicherzeitraum num ..4 > 0.
    let expected = HiwdusV5 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: DepotTurnoverParameters { retention_days: num(90) },
    };
    assert_decodes(b"HIWDUS:13:5:4+1+1+0+90'", &expected);
    assert_encodes(&expected, 13, Some(4), b"HIWDUS:13:5:4+1+1+0+90'");
    missing::<HiwdusV5>(&[(b"HIWDUS:13:5:4+1+1+0'", "parameters")]);
    malformed::<HiwdusV5>(&[(b"HIWDUS:13:5:4+1+1+0+0'", "parameters")]);
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkwduV5 {
            depot: generated::ktv(generator),
            all_depots: generator.one_in(2),
            security: optional(generator, |generator| SecurityReference {
                kind: ReferenceKind::BankInternal,
                code: generated::an(generator),
            }),
            from: optional(generator, generated::day),
            to: optional(generator, generated::day),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        assert_value_round_trip(&HiwduV5 { turnovers: generated::bytes(generator, 800) }, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [HBCI 2.2] VII.4.3.2 version 4, [Messages C.4.3.2] version 5.
    assert_eq!((Hkwdu::ID, Hkwdu::IMPLEMENTED), (HkwduV5::ID, [4, 5].as_slice()));
    assert_eq!((Hiwdu::ID, Hiwdu::IMPLEMENTED), (HiwduV5::ID, [4, 5].as_slice()));
    assert_eq!((Hiwdus::ID, Hiwdus::IMPLEMENTED), (HiwdusV5::ID, [4, 5].as_slice()));
}
