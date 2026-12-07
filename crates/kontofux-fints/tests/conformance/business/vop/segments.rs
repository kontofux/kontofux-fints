//! [VOP C.10.7.1.1] HKVPP and HIVPPS, [C.10.7.1.2] HKVPA and HIVPAS,
//! [C.10.7.2] HKVOO, HIVOO and HIVOOS: identifier, version and kind,
//! examples built from the tables, canonical encoding and the tables.

use kontofux_fints::v3::segment::business::vop::{
    CheckParameters, Hivoo, HivooV1, Hivoos, HivoosV1, Hivpas, HivpasV1, Hivpp, HivppV1, Hivpps, HivppsV1, Hkvoo,
    HkvooV1, Hkvpa, HkvpaV1, Hkvpp, HkvppV1, OptOutParameters, ReportDelivery, ReportDescriptors, ReportFormats,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role};

use super::{NOTICE, hkvpp, id, pain002_descriptor};
use crate::business::values::{descriptor, segment_row, touchdown};
use crate::segments::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num, sid};

#[test]
fn every_vop_segment_has_the_identifier_version_and_kind_of_its_table() {
    // The "Format" blocks: Kennung, Version, Segmentart and Sender.
    let rows = [
        (segment_row::<HkvppV1>(), "HKVPP", 1, Role::Request), // VOP C.10.7.1.1 Kundenauftrag
        (segment_row::<HivppV1>(), "HIVPP", 1, Role::Response), // VOP C.10.7.1.1 Kreditinstitutsrückmeldung
        (segment_row::<HivppsV1>(), "HIVPPS", 1, Role::Parameter), // VOP C.10.7.1.1 Bankparameterdaten
        (segment_row::<HkvpaV1>(), "HKVPA", 1, Role::Request), // VOP C.10.7.1.2 Kundenauftrag
        (segment_row::<HivpasV1>(), "HIVPAS", 1, Role::Parameter), // VOP C.10.7.1.2 Bankparameterdaten
        (segment_row::<HkvooV1>(), "HKVOO", 1, Role::Request), // VOP C.10.7.2 Kundenauftrag
        (segment_row::<HivooV1>(), "HIVOO", 1, Role::Response), // VOP C.10.7.2 Kreditinstitutsrückmeldung
        (segment_row::<HivoosV1>(), "HIVOOS", 1, Role::Parameter), // VOP C.10.7.2 Bankparameterdaten
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn the_families_name_version_1() {
    // [ARCHITECTURE §5.1] one variant per implemented version; [VOP C.10.7]
    // defines version 1 of each segment.
    let families = [
        (Hkvpp::ID, Hkvpp::IMPLEMENTED),
        (Hivpp::ID, Hivpp::IMPLEMENTED),
        (Hivpps::ID, Hivpps::IMPLEMENTED),
        (Hkvpa::ID, Hkvpa::IMPLEMENTED),
        (Hivpas::ID, Hivpas::IMPLEMENTED),
        (Hkvoo::ID, Hkvoo::IMPLEMENTED),
        (Hivoo::ID, Hivoo::IMPLEMENTED),
        (Hivoos::ID, Hivoos::IMPLEMENTED),
    ];
    let ids: Vec<_> = families.iter().map(|(id, versions)| (id.as_str(), *versions)).collect();
    let one: &[u16] = &[1];
    let expected = ["HKVPP", "HIVPP", "HIVPPS", "HKVPA", "HIVPAS", "HKVOO", "HIVOO", "HIVOOS"].map(|id| (id, one));
    assert_eq!(ids, expected);
}

const HKVPP_FIRST: &[u8] = b"HKVPP:3:1+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10'";

#[test]
fn hkvpp_first_request_names_the_supported_pain002() {
    // [VOP C.10.7.1.1] Unterstützte Payment Status Reports M; the colons of
    // the URN are escaped [Formals H.1.3]; the rest is empty and truncated
    // [Formals H.1.5].
    assert_decodes(HKVPP_FIRST, &hkvpp());
    assert_encodes(&hkvpp(), 3, None, HKVPP_FIRST);
    assert_round_trip::<HkvppV1>(HKVPP_FIRST);
}

#[test]
fn hkvpp_lists_several_pain002_schemas_as_group_elements() {
    // [Messages D "Unterstütze Payment Status Reports"] up to 99 descriptors.
    let bytes = b"HKVPP:3:1+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.03:\
                  urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10'";
    let older = descriptor("urn:iso:std:iso:20022:tech:xsd:pain.002.001.03");
    let expected = HkvppV1 { reports: ReportDescriptors(vec![older, pain002_descriptor()]), ..hkvpp() };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HkvppV1>(bytes);
}

#[test]
fn hkvpp_polls_with_polling_id_and_touchdown() {
    // [VOP C.10.7.1.1] Polling-ID M with a touchdown point when the bank sent
    // one; Maximale Anzahl Einträge O if the BPD allow it, > 0.
    let bytes = b"HKVPP:3:1+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10+@8@POLL0001+100+TD0001'";
    let expected = HkvppV1 {
        polling_id: Some(id("POLL0001")),
        max_entries: Some(num(100)),
        touchdown: Some(touchdown("TD0001")),
        ..hkvpp()
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HkvppV1>(bytes);
}

#[test]
fn hkvpp_table() {
    // [VOP C.10.7.1.1] Unterstützte Payment Status Reports M; Polling-ID bin;
    // Maximale Anzahl Einträge num ..4, > 0; Aufsetzpunkt an ..35;
    // [Messages D] Payment Status Report Descriptor an ..256.
    missing::<HkvppV1>(&[(b"HKVPP:3:1'", "reports"), (b"HKVPP:3:1++@8@POLL0001++TD0001'", "reports")]);
    malformed::<HkvppV1>(&[
        (b"HKVPP:3:1+urn+POLL0001++TD0001'", "polling_id"),
        (b"HKVPP:3:1+urn++0'", "max_entries"),
        (b"HKVPP:3:1+urn++010'", "max_entries"),
        (b"HKVPP:3:1+urn++10000'", "max_entries"),
    ]);
    too_long::<HkvppV1>(b"HKVPP:3:1+urn+++123456789012345678901234567890123456'");
    too_long::<HkvppV1>(format!("HKVPP:3:1+urn{}'", "x".repeat(254)).as_bytes());
}

#[test]
fn hkvpp_conditions_when_writing() {
    // [VOP C.10.7.1.1] Polling-ID N without a touchdown point; Maximale Anzahl
    // Einträge > 0; [Messages D] 1 to 99 Payment Status Report Descriptors.
    let cases = [
        (HkvppV1 { polling_id: Some(id("POLL0001")), ..hkvpp() }, EncodeError::NotAllowed { field: "polling_id" }),
        (HkvppV1 { max_entries: Some(num(0)), ..hkvpp() }, EncodeError::Invalid { field: "max_entries" }),
        (HkvppV1 { reports: ReportDescriptors(vec![]), ..hkvpp() }, EncodeError::Missing { field: "reports" }),
        (
            HkvppV1 { reports: ReportDescriptors(vec![pain002_descriptor(); 100]), ..hkvpp() },
            EncodeError::Invalid { field: "reports" },
        ),
    ];
    for (segment, error) in &cases {
        assert_encode_fails(segment, error.clone());
    }
}

const HIVPPS: &[u8] = b"HIVPPS:20:1:4+1+1+0+1000:J:V:N:J:\
    urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.03;urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10:\
    HKCCS:HKCSE:HKCCM:HKIPZ:HKIPM:HKCDE'";

fn check_parameters() -> CheckParameters {
    CheckParameters {
        max_transactions: num(1000),
        structured_notice: true,
        delivery: ReportDelivery::Complete,
        single_order_batches: false,
        max_entries_allowed: true,
        report_formats: ReportFormats(vec![
            descriptor("urn:iso:std:iso:20022:tech:xsd:pain.002.001.03"),
            pain002_descriptor(),
        ]),
        orders: ["HKCCS", "HKCSE", "HKCCM", "HKIPZ", "HKIPM", "HKCDE"].map(sid).to_vec(),
    }
}

fn hivpps() -> HivppsV1 {
    HivppsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: check_parameters(),
    }
}

#[test]
fn hivpps_example_decodes() {
    // [VOP C.10.7.1.1] Bankparameterdaten, [VOP D "Parameter Namensabgleich
    // Prüfauftrag"]: the Payment Status Report Datenformate are one element,
    // URNs separated by ";" [Messages D]; the orders that need VoP follow.
    assert_decodes(HIVPPS, &hivpps());
    assert_round_trip::<HivppsV1>(HIVPPS);
}

#[test]
fn hivpps_both_ways_of_delivery_and_unlimited_batches() {
    // [VOP D] Art der Lieferung S or V; Maximale Anzahl
    // CreditTransferTransactionInformation Opt-In 0 is unlimited.
    let bytes = b"HIVPPS:20:1:4+1+1+0+0:N:S:J:N:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10:HKCCS'";
    let parameters = CheckParameters {
        max_transactions: num(0),
        structured_notice: false,
        delivery: ReportDelivery::Stepwise,
        single_order_batches: true,
        max_entries_allowed: false,
        report_formats: ReportFormats(vec![pain002_descriptor()]),
        orders: vec![sid("HKCCS")],
    };
    assert_decodes(bytes, &HivppsV1 { parameters, ..hivpps() });
    assert_eq!(ReportDelivery::CODES, [(ReportDelivery::Stepwise, "S"), (ReportDelivery::Complete, "V")]);
}

#[test]
fn hivpps_table() {
    // [VOP C.10.7.1.1] the elements of [Formals D.6] M; [VOP D] the parameter
    // group: num ..7, jn, code S/V, jn, jn, an ..1024, an ..6 (1 or more).
    missing::<HivppsV1>(&[
        (b"HIVPPS:20:1:4++1+0+0:J:V:N:J:urn:HKCCS'", "max_orders"),
        (b"HIVPPS:20:1:4+1+1+0'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+0+0:J:V:N:J:urn'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+0+0:J:V:N:J::HKCCS'", "parameters"),
    ]);
    malformed::<HivppsV1>(&[
        (b"HIVPPS:20:1:4+1+1+0+12345678:J:V:N:J:urn:HKCCS'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+0+0:X:V:N:J:urn:HKCCS'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+0+0:J:P:N:J:urn:HKCCS'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+0+0:J:V:N:J:urn;;urn:HKCCS'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+0+0:J:V:N:J:urn:HKCCSXX'", "parameters"),
        (b"HIVPPS:20:1:4+1+1+5+0:J:V:N:J:urn:HKCCS'", "security_class"),
    ]);
    let formats = vec![super::PAIN_002; 23].join(";").replace(':', "?:");
    too_long::<HivppsV1>(format!("HIVPPS:20:1:4+1+1+0+0:J:V:N:J:{formats}:HKCCS'").as_bytes());
}

#[test]
fn hivpps_conditions_when_writing() {
    // [VOP D] VOP-pflichtiger Zahlungsverkehrsauftrag M (1 or more);
    // Unterstützte Payment Status Report Datenformate M, an ..1024.
    let parameters = |change: fn(&mut CheckParameters)| {
        let mut parameters = check_parameters();
        change(&mut parameters);
        HivppsV1 { parameters, ..hivpps() }
    };
    assert_encode_fails(&parameters(|p| p.orders.clear()), EncodeError::Missing { field: "parameters" });
    assert_encode_fails(&parameters(|p| p.report_formats.0.clear()), EncodeError::Missing { field: "parameters" });
    assert_encode_fails(
        &parameters(|p| p.report_formats.0 = vec![pain002_descriptor(); 23]),
        EncodeError::TooLong { field: "parameters", max: 1024 },
    );
}

#[test]
fn hkvpa_carries_the_vop_id() {
    // [VOP C.10.7.1.2] VOP-ID bin .., M: "Es ist der entsprechende Wert aus
    // HIVPP einzustellen."
    let bytes = b"HKVPA:3:1+@8@VOPID002'";
    let confirm = HkvpaV1 { vop_id: id("VOPID002") };
    assert_decodes(bytes, &confirm);
    assert_encodes(&confirm, 3, None, bytes);
    missing::<HkvpaV1>(&[(b"HKVPA:3:1'", "vop_id")]);
    malformed::<HkvpaV1>(&[(b"HKVPA:3:1+VOPID002'", "vop_id")]);
}

#[test]
fn hivpas_has_the_common_parameters_only() {
    // [VOP C.10.7.1.2] "Geschäftsvorfallspezifische Parameter existieren
    // nicht."
    let bytes = b"HIVPAS:21:1:4+1+1+0'";
    let expected = HivpasV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HivpasV1>(bytes);
    missing::<HivpasV1>(&[(b"HIVPAS:21:1:4+1+1'", "security_class")]);
}

#[test]
fn hkvoo_is_a_segment_head_only() {
    // [VOP C.10.7.2] Kundenauftrag: Segmentkopf, nothing else.
    assert_decodes(b"HKVOO:3:1'", &HkvooV1 {});
    assert_encodes(&HkvooV1 {}, 3, None, b"HKVOO:3:1'");
}

#[test]
fn hivoo_returns_a_vop_id_and_the_opt_out_notice() {
    // [VOP C.10.7.2] VOP-ID bin .. M; Aufklärungstext Opt-Out an ..65535 O.
    let bytes = b"HIVOO:5:1:3+@8@VOPID004+Bei Freigabe trotz Abweichung haftet die Bank nicht.'";
    let expected = HivooV1 { vop_id: id("VOPID004"), notice: Some(an(NOTICE)) };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HivooV1>(bytes);
    missing::<HivooV1>(&[(b"HIVOO:5:1:3++Text'", "vop_id")]);
}

#[test]
fn hivoos_lists_the_batches_that_allow_an_opt_out() {
    // [VOP C.10.7.2] Bankparameterdaten; [VOP D "Parameter Namensabgleich
    // Opt-Out"] Aufklärungstext strukturiert jn M, Opt-Out
    // Zahlungsverkehrsauftrag an ..6 M (1 or more).
    let bytes = b"HIVOOS:22:1:4+1+1+0+J:HKCCM:HKIPM'";
    let expected = HivoosV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: OptOutParameters { structured_notice: true, orders: vec![sid("HKCCM"), sid("HKIPM")] },
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HivoosV1>(bytes);
    missing::<HivoosV1>(&[(b"HIVOOS:22:1:4+1+1+0+J'", "parameters")]);
    malformed::<HivoosV1>(&[(b"HIVOOS:22:1:4+1+1+0+X:HKCCM'", "parameters")]);
}
