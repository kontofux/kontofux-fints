//! [Messages C.10.2.3.2] HKCDN, HICDN and HICDNS version 1.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::standing::{
    HicdnV1, HicdnsV1, HkcdnV1, ModifyParameters, MonthDays, MonthlyRhythms, Weekdays, WeeklyRhythms,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{ACCOUNT, BINARY, ORDER, PAIN, borrowed, document, monthly, pain};
use crate::business::values::{date, kti};
use crate::segments::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// Built from the table: a change from the next execution (no
/// Ausführungsdatum) of an order with an id, with its details.
const HKCDN: &[u8] = concat!("HKCDN:3:1+", order!(), "++STO-0001+20260201:M:1:1'").as_bytes();

/// Built from the table: one scheduled change allowed, payee and amount
/// changeable, the schedule not except its day and last date.
const HICDNS: &[u8] = b"HICDNS:33:1:4+1+1+0+1:1:360:J:J:J:J:N:N:N:J:J:0102030612:01101520259899'";

fn hkcdn() -> HkcdnV1 {
    HkcdnV1 {
        account: kti(),
        descriptor: pain(),
        document: document(),
        execution_date: None,
        order_id: Some(an("STO-0001")),
        details: Some(monthly()),
    }
}

fn parameters() -> ModifyParameters {
    ModifyParameters {
        max_scheduled_changes: num(1),
        min_lead_days: num(1),
        max_lead_days: num(360),
        creditor_account_changeable: true,
        creditor_changeable: true,
        amount_changeable: true,
        remittance_changeable: true,
        first_date_changeable: false,
        unit_changeable: false,
        rhythm_changeable: false,
        day_changeable: true,
        last_date_changeable: true,
        monthly_rhythms: MonthlyRhythms::only(&[1, 2, 3, 6, 12]).unwrap(),
        month_days: MonthDays::only(&[1, 10, 15, 20, 25, 98, 99]).unwrap(),
        weekly_rhythms: None,
        weekdays: None,
    }
}

fn hicdns(parameters: ModifyParameters) -> HicdnsV1 {
    HicdnsV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters }
}

#[test]
fn hkcdn_changes_an_order_from_its_next_execution() {
    // [Messages C.10.2.3.2] the complete new document; Ausführungsdatum
    // empty (changes apply to the next execution); the order id; the
    // details, M while at most one scheduled change is allowed.
    assert_encodes(&hkcdn(), 3, None, HKCDN);
    assert_decodes(HKCDN, &hkcdn());
    assert_round_trip::<HkcdnV1>(HKCDN);
}

#[test]
fn hkcdn_schedules_a_change_without_new_details() {
    // [Messages C.10.2.3.2] Ausführungsdatum (`dat`) names when the change
    // takes effect; the details are N when several scheduled changes are
    // allowed and they do not change: cut at the end [Formals H.1.5].
    let scheduled = HkcdnV1 { execution_date: Some(date(2026, 7, 1)), details: None, ..hkcdn() };
    let bytes = format!("HKCDN:3:1+{ORDER}+20260701+STO-0001'");
    assert_encodes(&scheduled, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &scheduled);
}

#[test]
fn hkcdn_table() {
    // [Messages C.10.2.3.2] elements 2 to 4 M; Ausführungsdatum `dat` (only
    // existing dates [Formals B.4.2]); Auftragsidentifikation `an ..99`.
    let tail = "++STO-0001+20260201:M:1:1'";
    let missing_cases = [
        (format!("HKCDN:3:1++{PAIN}+{BINARY}{tail}"), "account"),
        (format!("HKCDN:3:1+{ACCOUNT}++{BINARY}{tail}"), "descriptor"),
        (format!("HKCDN:3:1+{ACCOUNT}+{PAIN}+{tail}"), "document"),
    ];
    missing::<HkcdnV1>(&borrowed(&missing_cases));
    let malformed_cases = [
        (format!("HKCDN:3:1+{ORDER}+20260231+STO-0001'"), "execution_date"),
        (format!("HKCDN:3:1+{ORDER}++STO-0001+20260201:M:0:1'"), "details"),
    ];
    malformed::<HkcdnV1>(&borrowed(&malformed_cases));
    too_long::<HkcdnV1>(format!("HKCDN:3:1+{ORDER}++{}'", "9".repeat(100)).as_bytes());
}

#[test]
fn hicdn_confirms_with_a_new_and_the_old_id() {
    // [Messages C.10.2.3.2] Auftragsidentifikation M, Auftragsidentifikation
    // alt O.
    let renamed = HicdnV1 { order_id: an("STO-0002"), old_order_id: Some(an("STO-0001")) };
    assert_encodes(&renamed, 4, Some(3), b"HICDN:4:1:3+STO-0002+STO-0001'");
    assert_round_trip::<HicdnV1>(b"HICDN:4:1:3+STO-0002+STO-0001'");
    assert_decodes(b"HICDN:4:1:3+STO-0001'", &HicdnV1 { order_id: an("STO-0001"), old_order_id: None });
}

#[test]
fn hicdn_table() {
    // [Messages C.10.2.3.2] Auftragsidentifikation M, `an ..99`.
    missing::<HicdnV1>(&[(b"HICDN:4:1:3'", "order_id"), (b"HICDN:4:1:3++STO-0001'", "order_id")]);
    too_long::<HicdnV1>(format!("HICDN:4:1:3+{}'", "9".repeat(100)).as_bytes());
}

#[test]
fn hicdns_lists_what_may_change() {
    // [Messages D "Parameter SEPA-Dauerauftrag ändern"] 16 elements; the
    // weekly ones absent at the end.
    assert_decodes(HICDNS, &hicdns(parameters()));
    assert_encodes(&hicdns(parameters()), 33, Some(4), HICDNS);
    assert_round_trip::<HicdnsV1>(HICDNS);
}

#[test]
fn hicdns_table() {
    // [Messages D "Parameter SEPA-Dauerauftrag ändern"] elements 1 to 14 M,
    // 16 M with 15; the flags are `jn`.
    missing::<HicdnsV1>(&[
        (b"HICDNS:33:1:4+1+1+0'", "parameters"),
        (b"HICDNS:33:1:4+1+1+0+1:1:360:J:J:J:J:N:N:N:J:J:0102030612'", "parameters"),
        (b"HICDNS:33:1:4+1+1+0+1:1:360:J:J:J:J:N:N:N:J:J:00:00:01'", "parameters"),
        (b"HICDNS:33:1:4+1+1+0+1:1:360:J:J:J::N:N:N:J:J:00:00'", "parameters"),
    ]);
    malformed::<HicdnsV1>(&[
        (b"HICDNS:33:1:4+1+1+0+1:1:360:J:J:J:X:N:N:N:J:J:00:00'", "parameters"),
        (b"HICDNS:33:1:4+1+1+0+x:1:360:J:J:J:J:N:N:N:J:J:00:00'", "parameters"),
        (b"HICDNS:33:1:4+1+1+0+1:1:360:J:J:J:J:N:N:N:J:J:00:00:01:9'", "parameters"),
    ]);
}

#[test]
fn hicdns_weekdays_go_with_weekly_rhythms_when_writing() {
    // [Messages D] Ausführungstage pro Woche: M if "Turnus in Wochen" is set,
    // N otherwise.
    let without_days = ModifyParameters { weekly_rhythms: Some(WeeklyRhythms::all()), ..parameters() };
    assert_encode_fails(&hicdns(without_days), EncodeError::Missing { field: "parameters" });
    let without_rhythms = ModifyParameters { weekdays: Some(Weekdays::all()), ..parameters() };
    assert_encode_fails(&hicdns(without_rhythms), EncodeError::NotAllowed { field: "parameters" });
}
