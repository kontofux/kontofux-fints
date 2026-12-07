//! [Messages C.4.1.4] Orderstreichung: HKWPS, HIWPS and HIWPSS in version
//! 3, with "Parameter Wertpapierorderstreichung" (DEG version 2)
//! [Messages D].

use kontofux_fints::v3::segment::business::securities::OrderStatus;
use kontofux_fints::v3::segment::business::securities::cancel::{
    CancellationParameters, Hiwps, HiwpsV3, Hiwpss, HiwpssV3, Hkwps, HkwpsV3,
};
use kontofux_fints::v3::segment::element::Txt;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::{depot, important_information, information_ref};
use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, segment_row};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, num};

fn hkwps() -> HkwpsV3 {
    HkwpsV3 { depot: Some(depot()), order_id: Some(an("ORDER-0001")), order_number: None, information: Vec::new() }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkwpsV3>(), "HKWPS", 3, Role::Request),
        (segment_row::<HiwpsV3>(), "HIWPS", 3, Role::Response),
        (segment_row::<HiwpssV3>(), "HIWPSS", 3, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkwps_names_depot_and_order() {
    // [Messages C.4.1.4] Depot ktv C, Auftragsidentifikation C, Ordernummer
    // C, Referenz auf wichtige Informationen C.
    let bytes = b"HKWPS:3:3+9900000001::280:12345678+ORDER-0001'";
    assert_encodes(&hkwps(), 3, None, bytes);
    assert_decodes(bytes, &hkwps());
    let by_number = HkwpsV3 { depot: None, order_id: None, order_number: Some(an("4711")), information: Vec::new() };
    assert_encodes(&by_number, 3, None, b"HKWPS:3:3+++4711'");
    assert_decodes(b"HKWPS:3:3+++4711'", &by_number);
    let acknowledged = HkwpsV3 { information: vec![information_ref()], ..hkwps() };
    let bytes = b"HKWPS:3:3+9900000001::280:12345678+ORDER-0001++1::20261201:4'";
    assert_encodes(&acknowledged, 3, None, bytes);
    assert_decodes(bytes, &acknowledged);
}

#[test]
fn hkwps_names_the_order_by_at_least_one_identifier() {
    // [Messages C.4.1.4] Auftragsidentifikation "M: „Ordernummer“ leer",
    // Ordernummer "M: „Auftragsidentifikation“ leer".
    missing::<HkwpsV3>(&[(b"HKWPS:3:3+9900000001::280:12345678'", "order_id")]);
    let anonymous = HkwpsV3 { order_id: None, ..hkwps() };
    assert_encode_fails(&anonymous, EncodeError::Missing { field: "order_id" });
}

#[test]
fn hiwps_confirms_or_asks_for_a_resubmission() {
    // [Messages C.4.1.4] Erneutes Senden erforderlich jn M, identifiers,
    // Wertpapierorderstatus (5: Orderstreichung vorgemerkt), Auftragsbezogene
    // Informationen, Wichtige Informationen.
    let recorded = HiwpsV3 {
        resend_required: false,
        order_id: Some(an("ORDER-0001")),
        order_number: None,
        status: Some(OrderStatus::CancellationRecorded),
        information: None,
        important_information: Vec::new(),
    };
    assert_decodes(b"HIWPS:4:3:3+N+ORDER-0001++5'", &recorded);
    assert_encodes(&recorded, 4, Some(3), b"HIWPS:4:3:3+N+ORDER-0001++5'");
    let held = HiwpsV3 {
        resend_required: true,
        status: None,
        information: Some(Txt::new("Bitte bestaetigen Sie die Hinweise.").unwrap()),
        important_information: vec![important_information()],
        ..recorded
    };
    let bytes = b"HIWPS:4:3:3+J+ORDER-0001+++Bitte bestaetigen Sie die Hinweise.\
+1::20261201:4:Bitte beachten Sie die Risikohinweise.'";
    assert_decodes(bytes, &held);
    assert_encodes(&held, 4, Some(3), bytes);
}

#[test]
fn hiwps_table() {
    missing::<HiwpsV3>(&[(b"HIWPS:4:3:3'", "resend_required")]);
    malformed::<HiwpsV3>(&[(b"HIWPS:4:3:3+N+ORDER-0001++99'", "status")]);
}

#[test]
fn hiwpss_names_whether_the_depot_is_required() {
    // [Messages D "Parameter Wertpapierorderstreichung"] Depot erforderlich,
    // Wichtige Informationen verpflichtend.
    let expected = HiwpssV3 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: CancellationParameters { depot_required: true, information_mandatory: false },
    };
    assert_decodes(b"HIWPSS:17:3:4+1+1+0+J:N'", &expected);
    assert_encodes(&expected, 17, Some(4), b"HIWPSS:17:3:4+1+1+0+J:N'");
    missing::<HiwpssV3>(&[(b"HIWPSS:17:3:4+1+1+0+J'", "parameters")]);
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkwpsV3 {
            depot: optional(generator, generated::ktv),
            order_id: Some(generated::an(generator)),
            order_number: optional(generator, generated::an),
            information: if generator.one_in(2) { vec![information_ref()] } else { Vec::new() },
        };
        assert_value_round_trip(&request, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E] WPS 3.
    assert_eq!((Hkwps::ID, Hkwps::IMPLEMENTED), (HkwpsV3::ID, [3].as_slice()));
    assert_eq!((Hiwps::ID, Hiwps::IMPLEMENTED), (HiwpsV3::ID, [3].as_slice()));
    assert_eq!((Hiwpss::ID, Hiwpss::IMPLEMENTED), (HiwpssV3::ID, [3].as_slice()));
}
