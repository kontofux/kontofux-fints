//! [Messages C.10.2.9.2] Status SEPA-Instant Payment Zahlung: HKIPS, HIIPS
//! and HIIPSS version 1, with literal bytes built from the tables.

use kontofux_fints::v3::segment::business::instant::{
    HiipsV1, HiipssV1, HkipsV1, InstantStatusParameters, SepaOrderStatus,
};
use kontofux_fints::v3::segment::business::standing::SupportedPainMessages;
use kontofux_fints::v3::segment::parameters::SecurityClass;

use crate::business::values::{PAIN_001, descriptor, kti};
use crate::segments::missing;
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

const PAIN: &str = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09";

#[test]
fn hkips_names_account_formats_and_order_id() {
    // [Messages C.10.2.9.2 a)] Kontoverbindung international, Unterstützte
    // SEPA pain messages, Auftragsidentifikation, all M.
    let hkips =
        HkipsV1 { account: kti(), formats: SupportedPainMessages(vec![descriptor(PAIN_001)]), order_id: an("IP-0001") };
    let bytes = format!("HKIPS:3:1+DE89370400440532013000:TESTDEFFXXX+{PAIN}+IP-0001'");
    assert_encodes(&hkips, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &hkips);
    let without = format!("HKIPS:3:1+DE89370400440532013000:TESTDEFFXXX+{PAIN}'");
    missing::<HkipsV1>(&[(without.as_bytes(), "order_id")]);
}

#[test]
fn hiips_reports_the_state_of_the_order() {
    // [Messages C.10.2.9.2 b)] account and Auftragsidentifikation M;
    // descriptor, document, Ablehnungsgrund O; Status 3 "in Bearbeitung".
    let bytes = b"HIIPS:4:1:3+DE89370400440532013000:TESTDEFFXXX+++IP-0001++3'";
    let hiips = crate::support::segments::decode::<HiipsV1>(bytes).unwrap().segment;
    assert_eq!((hiips.order_id.as_str(), hiips.status), ("IP-0001", Some(SepaOrderStatus::InProgress)));
    assert_round_trip::<HiipsV1>(bytes);
}

#[test]
fn hiipss_names_the_minimum_wait_and_the_formats() {
    // [Messages D "Parameter Status SEPA-Instant Payment Zahlung"] Minimale
    // Wartezeit (`num ..2`, M), Unterstützte SEPA-Datenformate (O, ..9).
    let parameters = InstantStatusParameters { min_wait: num(10), formats: vec![descriptor(PAIN_001)] };
    let hiipss =
        HiipssV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    let bytes = format!("HIIPSS:40:1:4+1+1+0+10:{PAIN}'");
    assert_decodes(bytes.as_bytes(), &hiipss);
    assert_encodes(&hiipss, 40, Some(4), bytes.as_bytes());
}
