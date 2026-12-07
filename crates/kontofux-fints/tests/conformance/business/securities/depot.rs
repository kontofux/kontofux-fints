//! [Messages C.4.3.1] Depotaufstellung: HKWPD, HIWPD and HIWPDS in version
//! 6, with "Parameter Depotaufstellung" (DEG version 2) [Messages D].

use kontofux_fints::types::Currency;
use kontofux_fints::v3::segment::business::securities::PriceQuality;
use kontofux_fints::v3::segment::business::securities::depot::{
    DepotStatementParameters, Hiwpd, HiwpdV6, Hiwpds, HiwpdsV6, Hkwpd, HkwpdV6,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::{MT535, depot};
use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, binary, bytes, segment_row, touchdown};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

fn hkwpd() -> HkwpdV6 {
    HkwpdV6 { depot: depot(), currency: None, price_quality: None, max_entries: None, touchdown: None }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkwpdV6>(), "HKWPD", 6, Role::Request),
        (segment_row::<HiwpdV6>(), "HIWPD", 6, Role::Response),
        (segment_row::<HiwpdsV6>(), "HIWPDS", 6, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkwpd_asks_for_the_holdings_of_a_depot() {
    // [Messages C.4.3.1] Depot ktv M; Währung, Kursqualität, Maximale
    // Anzahl Einträge, Aufsetzpunkt C.
    let plain = b"HKWPD:3:6+9900000001::280:12345678'";
    assert_encodes(&hkwpd(), 3, None, plain);
    assert_decodes(plain, &hkwpd());
    let everything = HkwpdV6 {
        currency: Some(Currency::new("USD").unwrap()),
        price_quality: Some(PriceQuality::Realtime),
        max_entries: Some(num(50)),
        touchdown: Some(touchdown("WPD-2")),
        ..hkwpd()
    };
    let bytes = b"HKWPD:3:6+9900000001::280:12345678+USD+2+50+WPD-2'";
    assert_encodes(&everything, 3, None, bytes);
    assert_decodes(bytes, &everything);
    let next_page = HkwpdV6 { touchdown: Some(touchdown("WPD-2")), ..hkwpd() };
    assert_encodes(&next_page, 3, None, b"HKWPD:3:6+9900000001::280:12345678++++WPD-2'");
}

#[test]
fn hkwpd_table() {
    // [Messages C.4.3.1] Kursqualität code 1 (1, 2) [D]; Währung cur;
    // Maximale Anzahl Einträge num ..4 > 0.
    missing::<HkwpdV6>(&[(b"HKWPD:3:6'", "depot"), (b"HKWPD:3:6++EUR'", "depot")]);
    malformed::<HkwpdV6>(&[
        (b"HKWPD:3:6+9900000001::280:12345678+EU'", "currency"),
        (b"HKWPD:3:6+9900000001::280:12345678++3'", "price_quality"),
        (b"HKWPD:3:6+9900000001::280:12345678+++0'", "max_entries"),
        (b"HKWPD:3:6+9900000001::280:12345678+++10000'", "max_entries"),
    ]);
    let zero = HkwpdV6 { max_entries: Some(num(0)), ..hkwpd() };
    assert_encode_fails(&zero, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hiwpd_carries_mt535_unchanged() {
    // [Messages C.4.3.1] Depotaufstellung bin M: MT 535, never escaped
    // [Formals H.1.4].
    let wire = [b"HIWPD:4:6:3+".as_slice(), &binary(MT535), b"'"].concat();
    let expected = HiwpdV6 { holdings: bytes(MT535) };
    assert_decodes(&wire, &expected);
    assert_encodes(&expected, 4, Some(3), &wire);
    assert_round_trip::<HiwpdV6>(&wire);
}

#[test]
fn hiwpd_table() {
    missing::<HiwpdV6>(&[(b"HIWPD:4:6:3'", "holdings")]);
    malformed::<HiwpdV6>(&[(b"HIWPD:4:6:3+:16R:GENL'", "holdings")]);
}

#[test]
fn hiwpds_names_what_the_customer_may_choose() {
    // [Messages C.4.3.1] "Depotaufstellung Parameter"; [Messages D
    // "Parameter Depotaufstellung"] Eingabe Anzahl Einträge erlaubt, Währung
    // der Depotaufstellung wählbar, Kursqualität wählbar.
    let expected = HiwpdsV6 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: DepotStatementParameters {
            max_entries_allowed: true,
            currency_selectable: false,
            price_quality_selectable: true,
        },
    };
    let bytes = b"HIWPDS:12:6:4+1+1+0+J:N:J'";
    assert_decodes(bytes, &expected);
    assert_encodes(&expected, 12, Some(4), bytes);
}

#[test]
fn hiwpds_table() {
    // All three flags are jn M [Messages D].
    missing::<HiwpdsV6>(&[(b"HIWPDS:12:6:4+1+1+0'", "parameters"), (b"HIWPDS:12:6:4+1+1+0+J:N'", "parameters")]);
    malformed::<HiwpdsV6>(&[
        (b"HIWPDS:12:6:4+1+1+0+J:X:J'", "parameters"),
        (b"HIWPDS:12:6:4+1+4+0+J:N:J'", "min_signatures"),
    ]);
}

#[test]
fn generated_segments_round_trip() {
    // [ARCHITECTURE §17] decode(encode(x)) == x.
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkwpdV6 {
            depot: generated::ktv(generator),
            currency: optional(generator, |_| Currency::new("CHF").unwrap()),
            price_quality: optional(generator, |generator| {
                if generator.one_in(2) { PriceQuality::Delayed } else { PriceQuality::Realtime }
            }),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        assert_value_round_trip(&HiwpdV6 { holdings: generated::bytes(generator, 800) }, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [HBCI 2.2] VII.4.3.1 version 5, [Messages C.4.3.1] version 6.
    assert_eq!((Hkwpd::ID, Hkwpd::IMPLEMENTED), (HkwpdV6::ID, [5, 6].as_slice()));
    assert_eq!((Hiwpd::ID, Hiwpd::IMPLEMENTED), (HiwpdV6::ID, [5, 6].as_slice()));
    assert_eq!((Hiwpds::ID, Hiwpds::IMPLEMENTED), (HiwpdsV6::ID, [5, 6].as_slice()));
}
