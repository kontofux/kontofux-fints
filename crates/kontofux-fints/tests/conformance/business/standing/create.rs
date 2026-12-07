//! [Messages C.10.2.3.1] HKCDE, HICDE and HICDES version 1; the rules of
//! the group Dauerauftragdetails [Messages D] and of the schedule lists of
//! the parameters.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::standing::{
    CreateParameters, HicdeV1, HicdesV1, HkcdeV1, MonthDays, MonthlyRhythms, StandingOrderDetails, TimeUnit, Weekdays,
    WeeklyRhythms,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{ACCOUNT, BINARY, ORDER, PAIN, borrowed, document, monthly, pain, vdate};
use crate::business::values::kti;
use crate::segments::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// Built from the table: a monthly order, no last date (truncated
/// [Formals H.1.5]).
const HKCDE: &[u8] = concat!("HKCDE:3:1+", order!(), "+20260201:M:1:1'").as_bytes();

/// Built from the table, with the examples of the data dictionary
/// [Messages D "Turnus in Monaten", "Ausführungstage pro Monat", "Turnus in
/// Wochen", "Ausführungstage pro Woche"].
const HICDES: &[u8] = b"HICDES:30:1:4+1+1+0+4:1:360:0102030612:01101520259899:01020408:12345'";

fn hkcde(details: StandingOrderDetails) -> HkcdeV1 {
    HkcdeV1 { account: kti(), descriptor: pain(), document: document(), details }
}

/// HKCDE with Dauerauftragdetails `details` as on the wire.
fn hkcde_with(details: &str) -> String {
    format!("HKCDE:3:1+{ORDER}+{details}'")
}

fn parameters() -> CreateParameters {
    CreateParameters {
        max_purpose_lines: num(4),
        min_lead_days: num(1),
        max_lead_days: num(360),
        monthly_rhythms: MonthlyRhythms::only(&[1, 2, 3, 6, 12]).unwrap(),
        month_days: MonthDays::only(&[1, 10, 15, 20, 25, 98, 99]).unwrap(),
        weekly_rhythms: Some(WeeklyRhythms::only(&[1, 2, 4, 8]).unwrap()),
        weekdays: Some(Weekdays::only(&[1, 2, 3, 4, 5]).unwrap()),
    }
}

fn hicdes(parameters: CreateParameters) -> HicdesV1 {
    HicdesV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters }
}

#[test]
fn hkcde_creates_a_monthly_order() {
    // [Messages C.10.2.3.1] kti, SEPA Descriptor, SEPA pain message,
    // Dauerauftragdetails; the document as `@95@` and raw bytes [Formals
    // H.1.4].
    assert_encodes(&hkcde(monthly()), 3, None, HKCDE);
    assert_decodes(HKCDE, &hkcde(monthly()));
    assert_round_trip::<HkcdeV1>(HKCDE);
}

#[test]
fn hkcde_details_are_virtual_dates() {
    // [Messages D "Dauerauftragdetails"] Erstmals/Letztmals ausführen am are
    // `vdat`: the 31st exists in every month [Formals B.4.2]. Ultimo is 99.
    let ultimo = StandingOrderDetails {
        first: vdate(2026, 1, 31),
        unit: TimeUnit::Month,
        rhythm: num(1),
        day: num(99),
        last: Some(vdate(2026, 4, 31)),
    };
    let bytes = hkcde_with("20260131:M:1:99:20260431");
    assert_decodes(bytes.as_bytes(), &hkcde(ultimo));
    assert_round_trip::<HkcdeV1>(bytes.as_bytes());
}

#[test]
fn hkcde_runs_weekly() {
    // [Messages D "Zeiteinheit"] W; Turnus 2 (every two weeks); Ausführungstag
    // 5 (Friday) [Messages D "Ausführungstage pro Woche"].
    let weekly = StandingOrderDetails { unit: TimeUnit::Week, rhythm: num(2), day: num(5), ..monthly() };
    assert_encodes(&hkcde(weekly), 3, None, hkcde_with("20260201:W:2:5").as_bytes());
}

#[test]
fn hkcde_table() {
    // [Messages C.10.2.3.1] all four elements M.
    let details = "20260201:M:1:1";
    let missing_cases = [
        (format!("HKCDE:3:1++{PAIN}+{BINARY}+{details}'"), "account"),
        (format!("HKCDE:3:1+{ACCOUNT}++{BINARY}+{details}'"), "descriptor"),
        (format!("HKCDE:3:1+{ACCOUNT}+{PAIN}++{details}'"), "document"),
        (format!("HKCDE:3:1+{ORDER}'"), "details"),
    ];
    missing::<HkcdeV1>(&borrowed(&missing_cases));
    // A check digit that does not match; text where `bin` is required.
    let malformed_cases = [
        (format!("HKCDE:3:1+DE00370400440532013000:TESTDEFFXXX+{PAIN}+{BINARY}+{details}'"), "account"),
        (format!("HKCDE:3:1+{ACCOUNT}+{PAIN}+abc+{details}'"), "document"),
    ];
    malformed::<HkcdeV1>(&borrowed(&malformed_cases));
}

#[test]
fn hkcde_details_table() {
    // [Messages D "Dauerauftragdetails"] all but the last date M; Zeiteinheit
    // M or W; Turnus and Ausführungstag `> 0`; Turnus 1 to 12 months
    // [D "Turnus"]; weekdays 1 to 7 [D "Ausführungstage pro Woche"]; `vdat`
    // has at most 31 days [Formals B.4.2].
    let missing_cases = [
        (hkcde_with(":M:1:1"), "details"),
        (hkcde_with("20260201::1:1"), "details"),
        (hkcde_with("20260201:M::1"), "details"),
        (hkcde_with("20260201:M:1"), "details"),
    ];
    missing::<HkcdeV1>(&borrowed(&missing_cases));
    let malformed_cases = [
        (hkcde_with("20260201:X:1:1"), "details"),
        (hkcde_with("20260201:M:0:1"), "details"),
        (hkcde_with("20260201:M:1:0"), "details"),
        (hkcde_with("20260201:M:13:1"), "details"),
        (hkcde_with("20260201:W:1:8"), "details"),
        (hkcde_with("20260232:M:1:1"), "details"),
        (hkcde_with("20260201:M:1:1:20261301"), "details"),
    ];
    malformed::<HkcdeV1>(&borrowed(&malformed_cases));
}

#[test]
fn hkcde_details_out_of_range_when_writing() {
    // [Messages D "Turnus"] M: 1 to 12, W: 1 to 52, `> 0`; [D
    // "Ausführungstag"] `> 0`; [D "Ausführungstage pro Monat"] 1 to 30 and
    // 97 to 99, the 31st is coded as 99; [D "Ausführungstage pro Woche"] 1
    // to 7.
    let cases = [
        (TimeUnit::Month, 0, 1),
        (TimeUnit::Month, 13, 1),
        (TimeUnit::Week, 53, 1),
        (TimeUnit::Month, 1, 0),
        (TimeUnit::Month, 1, 31),
        (TimeUnit::Month, 1, 96),
        (TimeUnit::Week, 1, 8),
    ];
    for (unit, rhythm, day) in cases {
        let details = StandingOrderDetails { unit, rhythm: num(rhythm), day: num(day), ..monthly() };
        assert_encode_fails(&hkcde(details), EncodeError::Invalid { field: "details" });
    }
}

#[test]
fn hicde_returns_the_order_id() {
    // [Messages C.10.2.3.1] Auftragsidentifikation `an ..99`, O.
    let confirmed = HicdeV1 { order_id: Some(an("STO-0001")) };
    assert_encodes(&confirmed, 4, Some(3), b"HICDE:4:1:3+STO-0001'");
    assert_round_trip::<HicdeV1>(b"HICDE:4:1:3+STO-0001'");
    assert_decodes(b"HICDE:4:1:3'", &HicdeV1 { order_id: None });
    too_long::<HicdeV1>(format!("HICDE:4:1:3+{}'", "9".repeat(100)).as_bytes());
}

#[test]
fn hicdes_lists_the_allowed_schedules() {
    // [Messages C.10.2.3.1] HICDES: the values ascending as a chain of
    // two-digit numbers (one digit for weekdays).
    assert_decodes(HICDES, &hicdes(parameters()));
    assert_encodes(&hicdes(parameters()), 30, Some(4), HICDES);
    assert_round_trip::<HicdesV1>(HICDES);
}

#[test]
fn hicdes_all_values_and_no_weekly_orders() {
    // [Messages D] `00` allows every Turnus and day; without "Turnus in
    // Wochen" there are no weekly orders; weekday `0` is "täglich".
    let monthly_only = CreateParameters {
        monthly_rhythms: MonthlyRhythms::all(),
        month_days: MonthDays::all(),
        weekly_rhythms: None,
        weekdays: None,
        ..parameters()
    };
    assert_decodes(b"HICDES:30:1:4+1+1+0+4:1:360:00:00'", &hicdes(monthly_only.clone()));
    let daily = CreateParameters {
        weekly_rhythms: Some(WeeklyRhythms::all()),
        weekdays: Some(Weekdays::all()),
        ..monthly_only
    };
    assert_round_trip::<HicdesV1>(b"HICDES:30:1:4+1+1+0+4:1:360:00:00:00:0'");
    assert_decodes(b"HICDES:30:1:4+1+1+0+4:1:360:00:00:00:0'", &hicdes(daily));
}

#[test]
fn hicdes_table() {
    // [Formals D.6] the parameter head M; [Messages D "Parameter
    // SEPA-Dauerauftrag einrichten"] elements 1 to 5 M, 7 M with 6.
    missing::<HicdesV1>(&[
        (b"HICDES:30:1:4++1+0+4:1:360:00:00'", "max_orders"),
        (b"HICDES:30:1:4+1+1+0'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:01'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:01:01:01'", "parameters"),
    ]);
    malformed::<HicdesV1>(&[
        (b"HICDES:30:1:4+1+1+5+4:1:360:00:00'", "security_class"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:010:00'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:13:00'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:0001:00'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:00:31'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:00:00:53:1'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:00:00:01:8'", "parameters"),
        (b"HICDES:30:1:4+1+1+0+4:1:360:00:0x'", "parameters"),
    ]);
}

#[test]
fn hicdes_weekdays_go_with_weekly_rhythms_when_writing() {
    // [Messages D] Ausführungstage pro Woche: M if "Turnus in Wochen" is set,
    // N otherwise.
    let without_days = CreateParameters { weekdays: None, ..parameters() };
    assert_encode_fails(&hicdes(without_days), EncodeError::Missing { field: "parameters" });
    let without_rhythms = CreateParameters { weekly_rhythms: None, ..parameters() };
    assert_encode_fails(&hicdes(without_rhythms), EncodeError::NotAllowed { field: "parameters" });
}
