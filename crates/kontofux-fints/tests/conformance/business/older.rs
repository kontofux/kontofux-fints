//! The older segment versions real banks still offer instead of the
//! current ones: from [HBCI 2.2] (HKSAL 5, HKKAZ 5,
//! HKWPD 5, HKWDU 4), the archive of [PINTAN E.2.1.4] (HKTAB 4) and the
//! change request [CR0540] (HKCDB, HICDB, HICDBS, HKCDL, HICDLS 2).
//!
//! The parameter segments of the HBCI 2.2 versions have no
//! "Sicherheitsklasse" ([HBCI 2.2] IV.6; examples `HISALS:13:5:5+1+2'`,
//! `HIKAZS:11:5:5+1+2+60:J:J'`), as real parameter data still show them.

use kontofux_fints::types::Currency;
use kontofux_fints::v3::segment::business::balance::{HisalV5, HisalsV5, HksalV5, HksalV6};
use kontofux_fints::v3::segment::business::securities::depot::{DepotStatementParameters, HiwpdV5, HiwpdsV5, HkwpdV5};
use kontofux_fints::v3::segment::business::securities::turnovers::{
    DepotTurnoverParameters, HiwduV4, HiwdusV4, HkwduV4,
};
use kontofux_fints::v3::segment::business::standing::{
    DeleteParametersV2, HicdbV1, HicdbV2, HicdbsV2, HicdlsV2, HkcdbV2, HkcdlV1, HkcdlV2, ListParametersV2,
    StandingOrderDetailsV4, SupportedPainMessages, TimeUnit,
};
use kontofux_fints::v3::segment::business::statement::{HikazV5, HikazsV5, HkkazV5, StatementParameters};
use kontofux_fints::v3::segment::element::VirtualDate;
use kontofux_fints::v3::segment::group::{CreditDebit, Sdo};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::pintan::{
    HitabV4, HitabsV4, HktabV4, TanMediumClass, TanMediumKind, TanMediumStatus, TanMediumV4, TanUsageOption,
};
use kontofux_fints::v3::segment::{Role, Segment};

use super::values::{PAIN_001, bytes, date, descriptor, eur, kti, ktv, segment_row, time, touchdown};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HksalV5>(), "HKSAL", 5, Role::Request),
        (segment_row::<HisalV5>(), "HISAL", 5, Role::Response),
        (segment_row::<HisalsV5>(), "HISALS", 5, Role::Parameter),
        (segment_row::<HkkazV5>(), "HKKAZ", 5, Role::Request),
        (segment_row::<HikazV5>(), "HIKAZ", 5, Role::Response),
        (segment_row::<HikazsV5>(), "HIKAZS", 5, Role::Parameter),
        (segment_row::<HkwpdV5>(), "HKWPD", 5, Role::Request),
        (segment_row::<HiwpdV5>(), "HIWPD", 5, Role::Response),
        (segment_row::<HiwpdsV5>(), "HIWPDS", 5, Role::Parameter),
        (segment_row::<HkwduV4>(), "HKWDU", 4, Role::Request),
        (segment_row::<HiwduV4>(), "HIWDU", 4, Role::Response),
        (segment_row::<HiwdusV4>(), "HIWDUS", 4, Role::Parameter),
        (segment_row::<HktabV4>(), "HKTAB", 4, Role::Request),
        (segment_row::<HitabV4>(), "HITAB", 4, Role::Response),
        (segment_row::<HitabsV4>(), "HITABS", 4, Role::Parameter),
        (segment_row::<HkcdbV2>(), "HKCDB", 2, Role::Request),
        (segment_row::<HicdbV2>(), "HICDB", 2, Role::Response),
        (segment_row::<HicdbsV2>(), "HICDBS", 2, Role::Parameter),
        (segment_row::<HkcdlV2>(), "HKCDL", 2, Role::Request),
        (segment_row::<HicdlsV2>(), "HICDLS", 2, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hksal_5_has_the_elements_of_version_6() {
    // [HBCI 2.2] VII.2.2 a: Kontoverbindung Auftraggeber ktv M, Alle Konten
    // jn M, Maximale Anzahl Einträge num ..4 K >0, Aufsetzpunkt an ..35 K.
    let v6 = HksalV6 { account: ktv(), all_accounts: false, max_entries: None, touchdown: None };
    let bytes = b"HKSAL:3:5+1234567890::280:12345678+N'";
    assert_encodes(&HksalV5::from(v6), 3, None, bytes);
    assert_round_trip::<HksalV5>(b"HKSAL:3:5+1234567890::280:12345678+N+10+TD0001'");
    missing::<HksalV5>(&[(b"HKSAL:3:5+1234567890::280:12345678'", "all_accounts")]);
    malformed::<HksalV5>(&[(b"HKSAL:3:5+1234567890::280:12345678+N+0'", "max_entries")]);
}

#[test]
fn hisal_5_reads_booking_date_and_time_as_two_elements() {
    // [HBCI 2.2] VII.2.2 b, example "HISAL:4:5:3+1234567::280:10020030+Giro
    // Spezial+DEM+C:1000,:DEM:19960701+D:500,:DEM:19960701+5000,:DEM+
    // 7138,35:DEM+1476,98:DEM+19960501+121545'" with the synthetic account,
    // EUR and 2026; Buchungsdatum dat K, Buchungsuhrzeit tim K, Fälligkeit
    // dat K, no Überziehung.
    let bytes = b"HISAL:4:5:3+1234567890::280:12345678+Giro Spezial+EUR+C:1000,:EUR:20261201+\
D:500,:EUR:20261201+5000,:EUR+7138,35:EUR+1476,98:EUR+20261130+121545'";
    let sdo = |sign, amount| Sdo { sign, amount, date: date(2026, 12, 1), time: None };
    let expected = HisalV5 {
        account: ktv(),
        product_name: an("Giro Spezial"),
        currency: Currency::new("EUR").unwrap(),
        booked: sdo(CreditDebit::Credit, eur(1000, 0)),
        pending: Some(sdo(CreditDebit::Debit, eur(500, 0))),
        credit_line: Some(eur(5000, 0)),
        available: Some(eur(713835, 2)),
        used: Some(eur(147698, 2)),
        booking_date: Some(date(2026, 11, 30)),
        booking_time: Some(time(12, 15, 45)),
        due_date: None,
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HisalV5>(bytes);
}

#[test]
fn hisals_5_has_no_security_class() {
    // [HBCI 2.2] VII.2.2 c, example "HISALS:13:5:5+1+2'"; comdirect's
    // parameter data in this shape.
    let expected = HisalsV5 { max_orders: num(1), min_signatures: num(2) };
    assert_decodes(b"HISALS:13:5:5+1+2'", &expected);
    assert_encodes(&expected, 13, Some(5), b"HISALS:13:5:5+1+2'");
}

#[test]
fn hkkaz_5_hikaz_5_and_hikazs_5() {
    // [HBCI 2.2] VII.2.1.1: HKKAZ ktv, Alle Konten, Von/Bis Datum, Maximale
    // Anzahl Einträge, Aufsetzpunkt; HIKAZ MT 940 and MT 942 as bin;
    // HIKAZS example "HIKAZS:11:5:5+1+2+60:J:J'".
    let request = HkkazV5 {
        account: ktv(),
        all_accounts: false,
        from: Some(date(2026, 11, 1)),
        to: None,
        max_entries: None,
        touchdown: Some(touchdown("TD0001")),
    };
    let wire = b"HKKAZ:3:5+1234567890::280:12345678+N+20261101+++TD0001'";
    assert_encodes(&request, 3, None, wire);
    assert_decodes(wire, &request);
    assert_round_trip::<HikazV5>(b"HIKAZ:4:5:3+@4@:20:+@4@:21:'");
    let parameters = HikazsV5 {
        max_orders: num(1),
        min_signatures: num(2),
        parameters: StatementParameters {
            retention_days: num(60),
            max_entries_allowed: true,
            all_accounts_allowed: true,
        },
    };
    assert_decodes(b"HIKAZS:11:5:5+1+2+60:J:J'", &parameters);
    // comdirect: up to 999 orders, 540 days.
    assert_round_trip::<HikazsV5>(b"HIKAZS:117:5:3+999+1+540:J:N'");
    malformed::<HikazsV5>(&[(b"HIKAZS:11:5:5+1+2+0:J:J'", "parameters")]);
}

#[test]
fn hkwpd_5_and_hiwpds_5() {
    // [HBCI 2.2] VII.4.3.1: Depot ktv, Währung cur K, Kursqualität num 1 K,
    // Maximale Anzahl Einträge, Aufsetzpunkt; HIWPD MT 535; HIWPDS
    // parameters jn:jn:jn without Sicherheitsklasse (a Sparkasse's
    // "HIWPDS:149:5:3+1+1+J:N:N'").
    let request = HkwpdV5 { depot: ktv(), currency: None, price_quality: None, max_entries: None, touchdown: None };
    assert_encodes(&request, 3, None, b"HKWPD:3:5+1234567890::280:12345678'");
    assert_round_trip::<HkwpdV5>(b"HKWPD:3:5+1234567890::280:12345678+EUR+1++TD0001'");
    assert_round_trip::<HiwpdV5>(b"HIWPD:4:5:3+@4@:16R'");
    let parameters = HiwpdsV5 {
        max_orders: num(1),
        min_signatures: num(1),
        parameters: DepotStatementParameters {
            max_entries_allowed: true,
            currency_selectable: false,
            price_quality_selectable: false,
        },
    };
    assert_decodes(b"HIWPDS:149:5:3+1+1+J:N:N'", &parameters);
}

#[test]
fn hkwdu_4_and_hiwdus_4() {
    // [HBCI 2.2] VII.4.3.2: Depot, Alle Depots, Wertpapierreferenz
    // (Referenzart:Wertpapiercode), Zeitraum von/bis, Maximale Anzahl
    // Einträge, Aufsetzpunkt; HIWDU MT 536; HIWDUS Speicherzeitraum (a
    // Sparkasse's "HIWDUS:148:4:3+3+1+999'").
    let request = HkwduV4 {
        depot: ktv(),
        all_depots: false,
        security: None,
        from: Some(date(2026, 1, 1)),
        to: Some(date(2026, 11, 30)),
        max_entries: None,
        touchdown: None,
    };
    assert_encodes(&request, 3, None, b"HKWDU:3:4+1234567890::280:12345678+N++20260101+20261130'");
    assert_round_trip::<HkwduV4>(b"HKWDU:3:4+1234567890::280:12345678+N+1:DE0005140008'");
    assert_round_trip::<HiwduV4>(b"HIWDU:4:4:3+@4@:16R'");
    let parameters = HiwdusV4 {
        max_orders: num(3),
        min_signatures: num(1),
        parameters: DepotTurnoverParameters { retention_days: num(999) },
    };
    assert_decodes(b"HIWDUS:148:4:3+3+1+999'", &parameters);
}

#[test]
fn hktab_4_lists_media_without_security_function() {
    // [PINTAN E.2.1.4]: HKTAB TAN-Medium-Art, TAN-Medium-Klasse #3; HITAB
    // TAN-Einsatzoption and TAN-Medium-Liste #4 (no "Sicherheitsfunktion,
    // kodiert"); HITABS without parameters.
    let request = HktabV4 { kind: TanMediumKind::All, class: TanMediumClass::All };
    assert_encodes(&request, 3, None, b"HKTAB:3:4+0+A'");
    let medium = TanMediumV4 {
        class: TanMediumClass::Mobile,
        status: TanMediumStatus::Active,
        card_number: None,
        card_sequence: None,
        card_kind: None,
        account: None,
        valid_from: None,
        valid_until: None,
        list_number: None,
        name: Some(kontofux_fints::types::TanMediumName::new("Handy").unwrap()),
        phone_masked: Some(an("+49***1234")),
        phone: None,
        sms_account: None,
        free_tans: None,
        last_used: None,
        activated_on: None,
    };
    let answer = HitabV4 { usage: TanUsageOption::AllActive, media: vec![medium] };
    let wire = b"HITAB:4:4:3+0+M:1:::::::::::Handy:?+49***1234'";
    assert_decodes(wire, &answer);
    assert_encodes(&answer, 4, Some(3), wire);
    let parameters = HitabsV4 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_decodes(b"HITABS:11:4:3+1+1+0'", &parameters);
}

/// Dauerauftragdetails version 4: from 1 February 2026, every month on the
/// 1st, at `time` [CR0540 Data Dictionary].
fn details_v4(time: Option<kontofux_fints::types::Time>) -> StandingOrderDetailsV4 {
    StandingOrderDetailsV4 {
        first: VirtualDate::new(2026, 2, 1).unwrap(),
        unit: TimeUnit::Month,
        rhythm: num(1),
        day: num(1),
        time,
        last: None,
    }
}

const PAIN: &str = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09";

#[test]
fn hicdb_2_carries_the_execution_time_of_details_version_4() {
    // [CR0540] A.1.1.1.4: HICDB with Dauerauftragdetails #4, whose fifth
    // element is "Ausführungsuhrzeit" (tim, O).
    let wire = format!("HICDB:4:2:3+DE89370400440532013000:TESTDEFFXXX+{PAIN}+@4@<a/>+STO-1+20260201:M:1:1:080000++J'");
    let listed = HicdbV2 {
        account: kti(),
        descriptor: descriptor(PAIN_001),
        document: bytes(b"<a/>"),
        order_id: Some(an("STO-1")),
        details: details_v4(Some(time(8, 0, 0))),
        suspension: None,
        changeable: Some(true),
        suspendable: None,
        deletable: None,
    };
    assert_decodes(wire.as_bytes(), &listed);
    assert_round_trip::<HicdbV2>(wire.as_bytes());
    let v1 = HicdbV1::from(listed);
    assert_eq!(v1.details, details_v4(None).without_time());
}

#[test]
fn hkcdb_2_has_the_elements_of_version_1() {
    // [CR0540] A.1.1.1.4: kti, Unterstützte SEPA pain messages,
    // Auftragsidentifikation, Maximale Anzahl Einträge, Aufsetzpunkt.
    let request = HkcdbV2 {
        account: kti(),
        formats: SupportedPainMessages(vec![descriptor(PAIN_001)]),
        order_id: None,
        max_entries: None,
        touchdown: None,
    };
    let wire = format!("HKCDB:3:2+DE89370400440532013000:TESTDEFFXXX+{PAIN}'");
    assert_encodes(&request, 3, None, wire.as_bytes());
}

#[test]
fn hicdbs_2_reads_the_shapes_real_banks_send() {
    // [CR0540] Parameter SEPA-Dauerauftragsbestand #2: Eingabe Anzahl
    // Einträge erlaubt, Zulässige Purpose codes (O), Unterstützte
    // SEPA-Datenformate (O ..9). A Sparkasse sends ";" as purpose codes, a
    // Volksbank leaves them empty and spells the schema with ".xsd".
    let sparkasse = format!("HICDBS:81:2:3+1+1+0+N:;:{PAIN}'");
    let decoded = HicdbsV2 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ListParametersV2 {
            max_entries_allowed: false,
            purpose_codes: Some(an(";")),
            formats: vec![descriptor(PAIN_001)],
        },
    };
    assert_decodes(sparkasse.as_bytes(), &decoded);
    assert_round_trip::<HicdbsV2>(b"HICDBS:81:2:3+1+1+0+N::sepade?:xsd?:pain.001.001.09.xsd'");
}

#[test]
fn hkcdl_2_and_hicdls_2() {
    // [CR0540] A.1.1.1.6: HKCDL as version 1 with Dauerauftragdetails #4;
    // HICDLS with Parameter SEPA-Dauerauftrag löschen #2.
    let v1 = HkcdlV1 {
        account: kti(),
        descriptor: None,
        document: None,
        execution_date: None,
        order_id: Some(an("STO-1")),
        details: details_v4(None).without_time(),
    };
    let wire = b"HKCDL:3:2+DE89370400440532013000:TESTDEFFXXX++++STO-1+20260201:M:1:1'";
    assert_encodes(&HkcdlV2::from(v1), 3, None, wire);
    let parameters = HicdlsV2 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: DeleteParametersV2 {
            min_lead_days: num(1),
            max_lead_days: num(360),
            scheduled_deletion: true,
            order_data_required: false,
            purpose_codes: None,
            formats: Vec::new(),
        },
    };
    assert_decodes(b"HICDLS:22:2:3+1+1+0+1:360:J:N'", &parameters);
    assert!(parameters.parameters.common().scheduled_deletion);
}

#[test]
fn version_5_requests_convert_from_version_6_without_loss() {
    // The operations build version 6 and convert: the wire is the same up
    // to the version number.
    let v6 = HksalV6 { account: ktv(), all_accounts: true, max_entries: Some(num(5)), touchdown: Some(touchdown("T")) };
    let v5 = HksalV5::from(v6.clone());
    assert_eq!(
        (v5.account, v5.all_accounts, v5.max_entries, v5.touchdown),
        (v6.account, true, v6.max_entries, v6.touchdown)
    );
    assert_eq!(HksalV5::VERSION, 5);
}
