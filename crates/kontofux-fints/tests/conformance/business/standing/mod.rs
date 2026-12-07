//! [Messages C.10.2.3] SEPA standing orders: HKCDE, HICDE, HICDES
//! (C.10.2.3.1), HKCDN, HICDN, HICDNS (C.10.2.3.2), HKCDB, HICDB, HICDBS
//! (C.10.2.3.4), HKCDL, HICDLS (C.10.2.3.6), HKCDU, HICDU, HICDUS
//! (C.10.2.3.3, with version 2 of [CR0540]), all version 1 [Messages E.1],
//! with the groups Dauerauftragdetails and Aussetzung [Messages D].
//!
//! The chapter has no example messages: every example here is built
//! strictly from the tables. The pain.001 document is a short synthetic
//! stand-in, which the segments carry as opaque binary data
//! [Formals H.1.4]; the SEPA descriptor is a URN whose colons are escaped
//! [Formals H.1.3].
//!
//! The rules of Dauerauftragdetails are tested once, through HKCDE
//! ([`create`]); the other segments carry the same group type.

/// The synthetic pain.001 document of the examples (95 bytes).
macro_rules! document {
    () => {
        r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pain.001.001.09"><CstmrCdtTrfInitn/></Document>"#
    };
}

/// Kontoverbindung international, SEPA Descriptor and SEPA pain message of
/// the examples, as on the wire: elements 2 to 4 of HKCDE, HKCDN, HICDB
/// and HKCDL.
macro_rules! order {
    () => {
        concat!(
            "DE89370400440532013000:TESTDEFFXXX+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09+@95@",
            document!()
        )
    };
}

mod create;
mod delete;
mod list;
mod modify;
mod properties;
mod suspend;

use kontofux_fints::types::SepaDescriptor;
use kontofux_fints::v3::segment::business::standing::{
    Hicdb, HicdbV1, Hicdbs, HicdbsV1, Hicde, HicdeV1, Hicdes, HicdesV1, Hicdls, HicdlsV1, Hicdn, HicdnV1, Hicdns,
    HicdnsV1, Hicdu, Hicdus, Hkcdb, HkcdbV1, Hkcde, HkcdeV1, Hkcdl, HkcdlV1, Hkcdn, HkcdnV1, Hkcdu,
    StandingOrderDetails, TimeUnit,
};
use kontofux_fints::v3::segment::element::{Bytes, VirtualDate};
use kontofux_fints::v3::segment::{Family, Role, Segment};

use super::values::{PAIN_001, bytes, descriptor};
use crate::support::segments::num;

/// Elements 2 to 4 of the order segments, for cases built with `format!`.
const ORDER: &str = order!();
/// The account of the examples on the wire.
const ACCOUNT: &str = "DE89370400440532013000:TESTDEFFXXX";
/// The descriptor of the examples on the wire.
const PAIN: &str = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09";
/// The document of the examples on the wire.
const BINARY: &str = concat!("@95@", document!());

/// The document of the examples as `bin`.
fn document() -> Bytes {
    bytes(document!().as_bytes())
}

/// The descriptor of the examples.
fn pain() -> SepaDescriptor {
    descriptor(PAIN_001)
}

/// A virtual date.
fn vdate(year: u16, month: u8, day: u8) -> VirtualDate {
    VirtualDate::new(year, month, day).unwrap()
}

/// Dauerauftragdetails `20260201:M:1:1`: from 1 February 2026, every month
/// on the 1st, until deleted.
fn monthly() -> StandingOrderDetails {
    StandingOrderDetails { first: vdate(2026, 2, 1), unit: TimeUnit::Month, rhythm: num(1), day: num(1), last: None }
}

/// Borrows owned `(bytes, field)` cases for `missing` and `malformed`.
fn borrowed<'a>(cases: &'a [(String, &'static str)]) -> Vec<(&'a [u8], &'static str)> {
    cases.iter().map(|(bytes, field)| (bytes.as_bytes(), *field)).collect()
}

fn row<S: Segment>() -> (String, u16, Role) {
    (S::ID.as_str().to_owned(), S::VERSION, S::ROLE)
}

fn family<F: Family>() -> (String, &'static [u16]) {
    (F::ID.as_str().to_owned(), F::IMPLEMENTED)
}

#[test]
fn every_segment_has_the_identifier_version_and_kind_of_its_table() {
    // "Kennung", "Version" and "Sender" of each table; parameter segments
    // refer to HKVVB.
    let rows = [
        (row::<HkcdeV1>(), ("HKCDE", 1, Role::Request)),     // C.10.2.3.1
        (row::<HicdeV1>(), ("HICDE", 1, Role::Response)),    // C.10.2.3.1
        (row::<HicdesV1>(), ("HICDES", 1, Role::Parameter)), // C.10.2.3.1
        (row::<HkcdnV1>(), ("HKCDN", 1, Role::Request)),     // C.10.2.3.2
        (row::<HicdnV1>(), ("HICDN", 1, Role::Response)),    // C.10.2.3.2
        (row::<HicdnsV1>(), ("HICDNS", 1, Role::Parameter)), // C.10.2.3.2
        (row::<HkcdbV1>(), ("HKCDB", 1, Role::Request)),     // C.10.2.3.4
        (row::<HicdbV1>(), ("HICDB", 1, Role::Response)),    // C.10.2.3.4
        (row::<HicdbsV1>(), ("HICDBS", 1, Role::Parameter)), // C.10.2.3.4
        (row::<HkcdlV1>(), ("HKCDL", 1, Role::Request)),     // C.10.2.3.6
        (row::<HicdlsV1>(), ("HICDLS", 1, Role::Parameter)), // C.10.2.3.6
    ];
    for ((id, version, role), expected) in rows {
        assert_eq!((id.as_str(), version, role), expected);
    }
}

#[test]
fn every_family_implements_its_versions() {
    // [Messages E.1] each standing order segment exists in version 1;
    // [CR0540] A.1.1.1.4, A.1.1.1.6 add list and deletion in version 2.
    let families = [
        (family::<Hkcde>(), "HKCDE", &[1][..]),
        (family::<Hicde>(), "HICDE", &[1]),
        (family::<Hicdes>(), "HICDES", &[1]),
        (family::<Hkcdn>(), "HKCDN", &[1]),
        (family::<Hicdn>(), "HICDN", &[1]),
        (family::<Hicdns>(), "HICDNS", &[1]),
        (family::<Hkcdb>(), "HKCDB", &[1, 2]),
        (family::<Hicdb>(), "HICDB", &[1, 2]),
        (family::<Hicdbs>(), "HICDBS", &[1, 2]),
        (family::<Hkcdl>(), "HKCDL", &[1, 2]),
        (family::<Hicdls>(), "HICDLS", &[1, 2]),
        (family::<Hkcdu>(), "HKCDU", &[1, 2]),
        (family::<Hicdu>(), "HICDU", &[1, 2]),
        (family::<Hicdus>(), "HICDUS", &[1, 2]),
    ];
    for ((id, versions), expected, expected_versions) in families {
        assert_eq!((id.as_str(), versions), (expected, expected_versions));
    }
}
