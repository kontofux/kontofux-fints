//! [Messages C.4.2.2.3] Orderstatus: HKWSO, HIWSO and HIWSOS in version 5,
//! with "Auftragsfilter" (DEG version 4), "Orderanzeigeinformation" (DEG
//! version 2) and "Parameter Orderstatus" (DEG version 3) [Messages D].

use kontofux_fints::v3::segment::business::securities::status::{
    Hiwso, HiwsoV5, Hiwsos, HiwsosV5, Hkwso, HkwsoV5, OrderStatusParameters,
};
use kontofux_fints::v3::segment::business::securities::{OrderDisplay, OrderFilter, OrderStatus};
use kontofux_fints::v3::segment::group::Tsp;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::{DEPOT, MT502, depot};
use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, binary, bytes, date, segment_row, time, touchdown};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, num};

fn hkwso() -> HkwsoV5 {
    HkwsoV5 {
        depot: depot(),
        all_depots: false,
        details_wanted: None,
        more_information: false,
        own_orders_only: false,
        order_id: None,
        order_number: None,
        from: None,
        to: None,
        filter: None,
        max_entries: None,
        touchdown: None,
    }
}

fn hiwso() -> HiwsoV5 {
    HiwsoV5 {
        depot: depot(),
        status: OrderStatus::Accepted,
        split: false,
        changeable: true,
        order_id: Some(an("ORDER-0001")),
        order_number: Some(an("4711")),
        recorded: Some(Tsp { date: date(2026, 12, 3), time: Some(time(10, 15, 0)) }),
        valid_until: Some(Tsp { date: date(2026, 12, 31), time: None }),
        display: None,
        execution_notice: None,
        settlement: None,
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkwsoV5>(), "HKWSO", 5, Role::Request),
        (segment_row::<HiwsoV5>(), "HIWSO", 5, Role::Response),
        (segment_row::<HiwsosV5>(), "HIWSOS", 5, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkwso_asks_for_every_order_of_a_depot() {
    // [Messages C.4.2.2.3] Depot M, Alle Depots M, Orderauskunft gewünscht
    // C (empty where the BPD do not allow it), Weitere Informationen
    // gewünscht M, Nur selbst erteilte Aufträge M.
    let bytes = b"HKWSO:3:5+9900000001::280:12345678+N++N+N'";
    assert_encodes(&hkwso(), 3, None, bytes);
    assert_decodes(bytes, &hkwso());
}

#[test]
fn hkwso_narrows_by_order_period_and_state() {
    // [Messages C.4.2.2.3] Auftragsidentifikation, Ordernummer, Zeitraum,
    // Auftragsfilter_V4 (1 to 9 states of element version 3, "Oder-
    // Verknüpfung" [Messages D "Auftragsfilter"]), Maximale Anzahl Einträge,
    // Aufsetzpunkt.
    let narrow = HkwsoV5 {
        all_depots: true,
        details_wanted: Some(true),
        more_information: true,
        own_orders_only: true,
        order_id: Some(an("ORDER-0001")),
        order_number: Some(an("4711")),
        from: Some(date(2026, 11, 1)),
        to: Some(date(2026, 11, 30)),
        filter: Some(OrderFilter(vec![OrderStatus::Recorded, OrderStatus::Accepted, OrderStatus::Executed])),
        max_entries: Some(num(50)),
        touchdown: Some(touchdown("WSO-2")),
        ..hkwso()
    };
    let bytes = b"HKWSO:3:5+9900000001::280:12345678+J+J+J+J+ORDER-0001+4711+20261101+20261130+1:2:6+50+WSO-2'";
    assert_encodes(&narrow, 3, None, bytes);
    assert_decodes(bytes, &narrow);
}

#[test]
fn hkwso_table() {
    missing::<HkwsoV5>(&[
        (b"HKWSO:3:5+9900000001::280:12345678+N'", "more_information"),
        (b"HKWSO:3:5+9900000001::280:12345678+N++N'", "own_orders_only"),
    ]);
    malformed::<HkwsoV5>(&[
        (b"HKWSO:3:5+9900000001::280:12345678+N++N+N+++++18'", "filter"),
        (b"HKWSO:3:5+9900000001::280:12345678+N++N+N+++++1:2:3:4:5:6:7:8:9:10'", "filter"),
    ]);
    let empty = HkwsoV5 { filter: Some(OrderFilter(Vec::new())), ..hkwso() };
    assert_encode_fails(&empty, EncodeError::Missing { field: "filter" });
}

#[test]
fn hiwso_reports_one_order() {
    // [Messages C.4.2.2.3] Depot, Wertpapierorderstatus (0 to 17),
    // Ordersplitt, Order änderbar, Auftragsidentifikation, Ordernummer,
    // Vormerkungszeitpunkt and Gültigkeitszeitpunkt (tsp [Messages B.6]).
    let bytes = b"HIWSO:4:5:3+9900000001::280:12345678+2+N+J+ORDER-0001+4711+20261203:101500+20261231'";
    assert_decodes(bytes, &hiwso());
    assert_encodes(&hiwso(), 4, Some(3), bytes);
}

#[test]
fn hiwso_reads_an_order_state_padded_with_a_leading_zero() {
    // [Messages D] Wertpapierorderstatus `code ..2`, element version 3 (0
    // to 17): "08" is read as 8 in `Tolerant` mode only.
    let bytes = b"HIWSO:4:5:3+9900000001::280:12345678+08+N+J+ORDER-0001+4711+20261203:101500+20261231'";
    super::assert_padded_status::<HiwsoV5>(bytes, |segment| Some(segment.status), Some(OrderStatus::Settled));
}

#[test]
fn hiwso_carries_the_order_copy_and_the_settlement() {
    // [Messages C.4.2.2.3] Orderanzeigeinformation (MT 502 with "/COPY",
    // Datum and Zeit Bestätigung/Ablehnung), Ausführungsanzeige (MT 513),
    // Wertpapierabrechnung (MT 515).
    let (notice, settlement) = (b":20C::SEME//513".as_slice(), b":20C::SEME//515".as_slice());
    let settled = HiwsoV5 {
        status: OrderStatus::Settled,
        changeable: false,
        order_id: None,
        recorded: None,
        valid_until: None,
        display: Some(OrderDisplay { order: bytes(MT502), date: Some(date(2026, 12, 3)), time: Some(time(10, 15, 1)) }),
        execution_notice: Some(bytes(notice)),
        settlement: Some(bytes(settlement)),
        ..hiwso()
    };
    let wire = [
        b"HIWSO:4:5:3+".as_slice(),
        DEPOT.as_bytes(),
        b"+8+N+N++4711+++",
        &binary(MT502),
        b":20261203:101501+",
        &binary(notice),
        b"+",
        &binary(settlement),
        b"'",
    ]
    .concat();
    assert_decodes(&wire, &settled);
    assert_encodes(&settled, 4, Some(3), &wire);
}

#[test]
fn hiwso_table() {
    // Wertpapierorderstatus M (element version 3: 0 to 17), Ordersplitt and
    // Order änderbar jn M.
    missing::<HiwsoV5>(&[
        (b"HIWSO:4:5:3+9900000001::280:12345678'", "status"),
        (b"HIWSO:4:5:3+9900000001::280:12345678+2+N'", "changeable"),
    ]);
    malformed::<HiwsoV5>(&[(b"HIWSO:4:5:3+9900000001::280:12345678+18+N+J+ORDER-0001'", "status")]);
}

#[test]
fn hiwso_names_the_order_by_at_least_one_identifier() {
    // [Messages C.4.2.2.3] Auftragsidentifikation "M: „Ordernummer“ leer",
    // Ordernummer "M: „Auftragsidentifikation“ leer".
    missing::<HiwsoV5>(&[(b"HIWSO:4:5:3+9900000001::280:12345678+2+N+J'", "order_id")]);
    let anonymous = HiwsoV5 { order_id: None, order_number: None, ..hiwso() };
    assert_encode_fails(&anonymous, EncodeError::Missing { field: "order_id" });
}

#[test]
fn hiwsos_names_what_may_be_asked() {
    // [Messages D "Parameter Orderstatus", group version 3]: Nur selbst
    // erteilte Aufträge wählbar, Orderauskunft gewünscht erlaubt, Längster
    // zurückliegender Zeitpunkt, Zulässige Abfragen (up to 99).
    let full = HiwsosV5 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: OrderStatusParameters {
            own_orders_selectable: true,
            details_allowed: true,
            lookback_days: Some(num(90)),
            allowed_queries: vec![num(1), num(2), num(4), num(5)],
        },
    };
    assert_decodes(b"HIWSOS:15:5:4+1+1+0+J:J:90:1:2:4:5'", &full);
    assert_encodes(&full, 15, Some(4), b"HIWSOS:15:5:4+1+1+0+J:J:90:1:2:4:5'");
    let plain = HiwsosV5 {
        parameters: OrderStatusParameters {
            own_orders_selectable: true,
            details_allowed: false,
            lookback_days: None,
            allowed_queries: Vec::new(),
        },
        ..full
    };
    assert_decodes(b"HIWSOS:15:5:4+1+1+0+J:N'", &plain);
    missing::<HiwsosV5>(&[(b"HIWSOS:15:5:4+1+1+0+J'", "parameters")]);
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkwsoV5 {
            depot: generated::ktv(generator),
            all_depots: generator.one_in(2),
            details_wanted: optional(generator, |generator| generator.one_in(2)),
            more_information: generator.one_in(2),
            own_orders_only: generator.one_in(2),
            order_id: optional(generator, generated::an),
            order_number: optional(generator, generated::an),
            from: optional(generator, generated::day),
            to: optional(generator, generated::day),
            filter: optional(generator, |_| OrderFilter(vec![OrderStatus::Executed, OrderStatus::Expired])),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        let response = HiwsoV5 {
            order_id: Some(generated::an(generator)),
            execution_notice: optional(generator, |generator| generated::bytes(generator, 300)),
            ..hiwso()
        };
        assert_value_round_trip(&response, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E] WSO 3, 4, 5: version 5 is implemented.
    assert_eq!((Hkwso::ID, Hkwso::IMPLEMENTED), (HkwsoV5::ID, [5].as_slice()));
    assert_eq!((Hiwso::ID, Hiwso::IMPLEMENTED), (HiwsoV5::ID, [5].as_slice()));
    assert_eq!((Hiwsos::ID, Hiwsos::IMPLEMENTED), (HiwsosV5::ID, [5].as_slice()));
}
