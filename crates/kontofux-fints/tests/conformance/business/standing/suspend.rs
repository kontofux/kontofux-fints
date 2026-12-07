//! [Messages C.10.2.3.3] HKCDU, HICDU and HICDUS version 1 and [CR0540]
//! A.1.1.1.3 version 2: the suspension of a listed standing order.

use kontofux_fints::v3::segment::business::standing::{
    HicduV1, HicduV2, HicdusV1, HicdusV2, HkcduV1, HkcduV2, StandingOrderDetailsV4, SuspendParameters,
    SuspendParametersV2, Suspension, SuspensionEnd, TimeUnit,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{ACCOUNT, PAIN, borrowed, document, monthly, pain, vdate};
use crate::business::values::{kti, time};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

/// Built from the table: suspends the next two executions of the order
/// with an id, from the next execution (no Ausführungsdatum).
const HKCDU: &[u8] = concat!("HKCDU:3:1+", order!(), "++STO-0001+20260201:M:1:1+N:::2'").as_bytes();

fn hkcdu() -> HkcduV1 {
    HkcduV1 {
        account: kti(),
        descriptor: pain(),
        document: document(),
        execution_date: None,
        order_id: Some(an("STO-0001")),
        details: monthly(),
        suspension: Suspension { yearly: false, from: None, end: SuspensionEnd::Count(num(2)), different_amount: None },
    }
}

fn suspend_parameters() -> SuspendParameters {
    SuspendParameters {
        max_scheduled_suspensions: num(0),
        min_lead_days: num(1),
        max_lead_days: num(360),
        end_input: num(3),
        yearly_allowed: true,
        different_amount_allowed: false,
    }
}

#[test]
fn hkcdu_suspends_the_listed_order() {
    // [Messages C.10.2.3.3 a)] kti, descriptor, document M; Ausführungsdatum
    // C; Auftragsidentifikation C; Dauerauftragdetails 3 and Aussetzung 3 M.
    assert_encodes(&hkcdu(), 3, None, HKCDU);
    assert_decodes(HKCDU, &hkcdu());
    assert_round_trip::<HkcduV1>(HKCDU);
    let without = [(format!("HKCDU:3:1+{ACCOUNT}+{PAIN}+@1@x++STO-0001+20260201:M:1:1'"), "suspension")];
    missing::<HkcduV1>(&borrowed(&without));
}

#[test]
fn hkcdu_2_carries_the_details_in_version_4() {
    // [CR0540 A.1.1.1.3 a)] the elements of version 1, Dauerauftragdetails
    // version 4 with Ausführungsuhrzeit (`tim`, O) as element 5.
    let mut v2 = HkcduV2::from(hkcdu());
    assert_eq!(
        v2.details,
        StandingOrderDetailsV4 {
            first: vdate(2026, 2, 1),
            unit: TimeUnit::Month,
            rhythm: num(1),
            day: num(1),
            time: None,
            last: None
        }
    );
    v2.details.time = Some(time(8, 0, 0));
    let wire = concat!("HKCDU:3:2+", order!(), "++STO-0001+20260201:M:1:1:080000+N:::2'").as_bytes();
    assert_encodes(&v2, 3, None, wire);
    assert_decodes(wire, &v2);
    malformed::<HkcduV2>(&[(
        concat!("HKCDU:3:2+", order!(), "++STO-0001+20260201:M:1:1:0800+N:::2'").as_bytes(),
        "details",
    )]);
}

#[test]
fn hicdu_confirms_with_the_order_id_in_both_versions() {
    // [Messages C.10.2.3.3 b), CR0540 A.1.1.1.3 b)] Auftragsidentifikation
    // M, Auftragsidentifikation alt O.
    let v1 = HicduV1 { order_id: an("STO-0002"), previous_order_id: Some(an("STO-0001")) };
    assert_decodes(b"HICDU:5:1:3+STO-0002+STO-0001'", &v1);
    let v2 = HicduV2 { order_id: an("STO-0002"), previous_order_id: None };
    assert_decodes(b"HICDU:5:2:3+STO-0002'", &v2);
    missing::<HicduV2>(&[(b"HICDU:5:2:3'", "order_id")]);
}

#[test]
fn hicdus_1_names_the_rules_of_a_suspension() {
    // [Messages D "Parameter SEPA-Dauerauftrag aussetzen" #1] six elements,
    // all M; Aussetzungseingabe 1, 2, 3.
    let hicdus = HicdusV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: suspend_parameters(),
    };
    let bytes = b"HICDUS:33:1:4+1+1+0+0:1:360:3:J:N'";
    assert_decodes(bytes, &hicdus);
    assert_encodes(&hicdus, 33, Some(4), bytes);
    malformed::<HicdusV1>(&[(b"HICDUS:33:1:4+1+1+0+0:1:360:4:J:N'", "parameters")]);
}

#[test]
fn hicdus_2_adds_purpose_codes_and_formats() {
    // [CR0540 Data Dictionary "Parameter SEPA-Dauerauftrag aussetzen" #2]
    // the elements of #1, then Zulässige Purpose codes (O) and Unterstützte
    // SEPA-Datenformate (O, up to 9); the maximum lead time not below the
    // minimum, as in #1.
    let parameters = SuspendParametersV2 {
        max_scheduled_suspensions: num(0),
        min_lead_days: num(1),
        max_lead_days: num(360),
        end_input: num(3),
        yearly_allowed: true,
        different_amount_allowed: false,
        purpose_codes: None,
        formats: vec![pain()],
    };
    let hicdus =
        HicdusV2 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    let bytes = format!("HICDUS:33:2:4+1+1+0+0:1:360:3:J:N::{PAIN}'");
    assert_decodes(bytes.as_bytes(), &hicdus);
    assert_encodes(&hicdus, 33, Some(4), bytes.as_bytes());
    assert_eq!(hicdus.parameters.common(), suspend_parameters());
    malformed::<HicdusV2>(&[(b"HICDUS:33:2:4+1+1+0+0:30:10:3:J:N'", "parameters")]);
}
