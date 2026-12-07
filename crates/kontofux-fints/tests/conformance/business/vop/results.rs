//! [VOP C.10.7.1.1] HIVPP, Namensabgleich Prüfergebnis: the result of a
//! single payment in every result code, the pain.002 of a batch, the
//! intermediate answers of the polling, the table and a round-trip
//! property.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::vop::{HivppV1, SingleResult, VopResult};

use super::{ACTUAL_NAME, NOTICE, binary, hivpp, id, pain002, pain002_descriptor, single, valid_until};
use crate::business::values::bytes;
use crate::segments::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_round_trip, num};

/// The answer to a single transfer with a complete result: VoP-ID, its
/// validity and the single result `result`.
fn complete(vop_id: &str, result: SingleResult) -> HivppV1 {
    HivppV1 { vop_id: Some(id(vop_id)), vop_id_valid_until: Some(valid_until()), result: Some(result), ..hivpp() }
}

const MATCH: &[u8] = b"HIVPP:5:1:3+@8@VOPID001+20261204:130000++++DE02120300000000202051::::RCVC'";
const CLOSE_MATCH: &[u8] = b"HIVPP:5:1:3+@8@VOPID002+20261204:130000++++\
    DE02120300000000202051::Maximilian Mustermann::RVMC+Bei Freigabe trotz Abweichung haftet die Bank nicht.'";
const NO_MATCH: &[u8] = b"HIVPP:5:1:3+@8@VOPID003+20261204:130000++++\
    DE02120300000000202051::::RVNM+Bei Freigabe trotz Abweichung haftet die Bank nicht.'";
const NOT_APPLICABLE: &[u8] = b"HIVPP:5:1:3+@8@VOPID004+20261204:130000++++\
    DE02120300000000202051::::RVNA:Keine Antwort der Empfaengerbank\
    +Bei Freigabe trotz Abweichung haftet die Bank nicht.'";
const PENDING: &[u8] = b"HIVPP:5:1:3+++@8@POLL0001+++DE02120300000000202051::::PDNG++2'";

/// `segment` with the notice of the examples.
fn with_notice(segment: HivppV1) -> HivppV1 {
    HivppV1 { notice: Some(an(NOTICE)), ..segment }
}

/// The canonical example of each result code [VOP D "VOP-Prüfergebnis"]:
/// the wire bytes and what they mean.
fn single_payment_examples() -> [(&'static [u8], HivppV1); 5] {
    let close = SingleResult { actual_name: Some(an(ACTUAL_NAME)), ..single(VopResult::CloseMatch) };
    let reason = Some(an("Keine Antwort der Empfaengerbank"));
    let unavailable = SingleResult { reason, ..single(VopResult::NotApplicable) };
    let pending = HivppV1 {
        polling_id: Some(id("POLL0001")),
        result: Some(single(VopResult::Pending)),
        wait: Some(num(2)),
        ..hivpp()
    };
    [
        (MATCH, complete("VOPID001", single(VopResult::Match))),
        (CLOSE_MATCH, with_notice(complete("VOPID002", close))),
        (NO_MATCH, with_notice(complete("VOPID003", single(VopResult::NoMatch)))),
        (NOT_APPLICABLE, with_notice(complete("VOPID004", unavailable))),
        (PENDING, pending),
    ]
}

#[test]
fn the_result_codes_are_those_of_vop_d() {
    // [VOP D "VOP-Prüfergebnis"] Codierung RCVC, RVNM, RVMC, RVNA, PDNG.
    let expected = [
        (VopResult::Match, "RCVC"),
        (VopResult::NoMatch, "RVNM"),
        (VopResult::CloseMatch, "RVMC"),
        (VopResult::NotApplicable, "RVNA"),
        (VopResult::Pending, "PDNG"),
    ];
    assert_eq!(VopResult::CODES, expected);
}

#[test]
fn every_result_code_of_a_single_payment_decodes() {
    // [VOP C.10.7.1.1] Ergebnis VOP-Prüfung Einzeltransaktion instead of a
    // pain.002; [VOP D] Abweichender Empfängername with RVMC, Grund RVNA with
    // RVNA; a pending result comes without VoP-ID, with polling id and
    // Wartezeit vor nächster Abfrage.
    for (bytes, expected) in single_payment_examples() {
        assert_decodes(bytes, &expected);
        assert_round_trip::<HivppV1>(bytes);
    }
}

#[test]
fn the_single_result_carries_iban_details_and_another_identifier() {
    // [VOP D] IBAN-Zusatzinformationen O; Anderes Identifikationsmerkmal O
    // without an actual name.
    let bytes = b"HIVPP:5:1:3+@8@VOPID001+++++DE02120300000000202051:Unterkonto 1::LEI:RCVC'";
    let result = SingleResult {
        iban_details: Some(an("Unterkonto 1")),
        other_identification: Some(an("LEI")),
        ..single(VopResult::Match)
    };
    assert_decodes(bytes, &HivppV1 { vop_id: Some(id("VOPID001")), result: Some(result), ..hivpp() });
    assert_round_trip::<HivppV1>(bytes);
}

/// A complete batch result: VoP-ID, validity, the pain.002 with `status`,
/// the notice.
fn batch(status: &str) -> (Vec<u8>, HivppV1) {
    let report = pain002(status);
    let wire = [
        b"HIVPP:5:1:3+@8@VOPID005+20261204:130000++urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10+".as_slice(),
        &binary(&report),
        b"++Bei Freigabe trotz Abweichung haftet die Bank nicht.'",
    ]
    .concat();
    let expected = HivppV1 {
        vop_id: Some(id("VOPID005")),
        vop_id_valid_until: Some(valid_until()),
        report_descriptor: Some(pain002_descriptor()),
        report: Some(bytes(&report)),
        notice: Some(an(NOTICE)),
        ..hivpp()
    };
    (wire, expected)
}

#[test]
fn every_result_code_of_a_batch_arrives_in_the_pain002_unchanged() {
    // [VOP C.10.7.1.1] Payment Status Report (bin ..) with its descriptor
    // (M with a report); the transaction status is inside the pain.002
    // [DFÜ-Abkommen Anlage 3], which FinTS carries as transparent data.
    for status in ["RCVC", "RVNM", "RVMC", "RVNA", "PDNG"] {
        let (wire, expected) = batch(status);
        assert_decodes(&wire, &expected);
        assert_round_trip::<HivppV1>(&wire);
    }
}

#[test]
fn an_intermediate_batch_answer_has_no_vop_id() {
    // [VOP C.10.7.1.1] "Bei Aufsetzpunktbehandlung ist das jeweilige Feld erst
    // im abschließend gelieferten HIVPP einzustellen."; [E.8.1] item 6.
    let report = pain002("PDNG");
    let wire = [
        b"HIVPP:5:1:3+++@8@POLL0001+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10+".as_slice(),
        &binary(&report),
        b"+++5'",
    ]
    .concat();
    let expected = HivppV1 {
        polling_id: Some(id("POLL0001")),
        report_descriptor: Some(pain002_descriptor()),
        report: Some(bytes(&report)),
        wait: Some(num(5)),
        ..hivpp()
    };
    assert_decodes(&wire, &expected);
    assert_round_trip::<HivppV1>(&wire);
}

#[test]
fn a_hivpp_without_result_is_complete() {
    // [VOP C.10.7.1.1] SRZ opt-out: only VoP-ID and notice; "Grundsätzlich
    // ist ein HIVPP ohne befüllte VOP-Prüfergebnisse zulässig"; [E.8.3.3]
    // SRZ direct debits: only the VoP-ID, possibly the filler "notprovided".
    let opt_out = b"HIVPP:5:1:3+@8@VOPID006++++++Bei Freigabe trotz Abweichung haftet die Bank nicht.'";
    assert_decodes(opt_out, &HivppV1 { vop_id: Some(id("VOPID006")), notice: Some(an(NOTICE)), ..hivpp() });
    assert_round_trip::<HivppV1>(opt_out);
    assert_decodes(b"HIVPP:5:1:3+@11@notprovided'", &HivppV1 { vop_id: Some(id("notprovided")), ..hivpp() });
}

#[test]
fn hivpp_table() {
    // [VOP C.10.7.1.1] VOP-ID bin; VOP-ID gültig bis tsp; Payment Status
    // Report bin; Wartezeit num 1; [VOP D] IBAN Empfänger an ..34 M,
    // VOP-Prüfergebnis code 4 M (RCVC, RVNM, RVMC, RVNA, PDNG).
    missing::<HivppV1>(&[
        (b"HIVPP:5:1:3++++++::::RCVC'", "result"),
        (b"HIVPP:5:1:3++++++DE02120300000000202051'", "result"),
    ]);
    malformed::<HivppV1>(&[
        (b"HIVPP:5:1:3+VOPID001'", "vop_id"),
        (b"HIVPP:5:1:3+@8@VOPID001+20261232:130000'", "vop_id_valid_until"),
        (b"HIVPP:5:1:3+++POLL0001'", "polling_id"),
        (b"HIVPP:5:1:3++++urn+<Document/>'", "report"),
        (b"HIVPP:5:1:3++++++DE02120300000000202051::::XXXX'", "result"),
        (b"HIVPP:5:1:3++++++DE00120300000000202051::::RCVC'", "result"),
        (b"HIVPP:5:1:3++++++DE02120300000000202051::::RCVC++10'", "wait"),
    ]);
    let long = |n| "x".repeat(n);
    too_long::<HivppV1>(format!("HIVPP:5:1:3+@8@VOPID001++++++{}'", long(65_536)).as_bytes());
    too_long::<HivppV1>(format!("HIVPP:5:1:3++++++DE02120300000000202051:{}:::RCVC'", long(141)).as_bytes());
    too_long::<HivppV1>(format!("HIVPP:5:1:3++++++DE02120300000000202051::{}::RVMC'", long(141)).as_bytes());
    too_long::<HivppV1>(format!("HIVPP:5:1:3++++++DE02120300000000202051:::{}:RCVC'", long(257)).as_bytes());
    too_long::<HivppV1>(format!("HIVPP:5:1:3++++++DE02120300000000202051::::RVNA:{}'", long(257)).as_bytes());
}

#[test]
fn the_pending_code_is_pdng_not_pndg() {
    // [VOP D "VOP-Prüfergebnis"] and [DFÜ-Abkommen Anlage 3] write PDNG; the
    // text of [VOP D "Art der Lieferung Payment Status Report"] spells it
    // PNDG, which is not a value of the code list.
    malformed::<HivppV1>(&[(b"HIVPP:5:1:3++++++DE02120300000000202051::::PNDG'", "result")]);
}

#[test]
fn hivpp_conditions_when_writing() {
    // [VOP C.10.7.1.1] VOP-ID gültig bis N without VoP-ID; Payment Status
    // Report Descriptor M with a report, N without; Payment Status Report N
    // with a single result.
    let report = || Some(bytes(b"<Document/>"));
    let cases = [
        (
            HivppV1 { vop_id_valid_until: Some(valid_until()), ..hivpp() },
            EncodeError::NotAllowed { field: "vop_id_valid_until" },
        ),
        (HivppV1 { report: report(), ..hivpp() }, EncodeError::Missing { field: "report_descriptor" }),
        (
            HivppV1 { report_descriptor: Some(pain002_descriptor()), ..hivpp() },
            EncodeError::NotAllowed { field: "report_descriptor" },
        ),
        (
            HivppV1 {
                report_descriptor: Some(pain002_descriptor()),
                report: report(),
                result: Some(single(VopResult::Match)),
                ..hivpp()
            },
            EncodeError::NotAllowed { field: "report" },
        ),
    ];
    for (segment, error) in &cases {
        assert_encode_fails(segment, error.clone());
    }
}

#[test]
fn single_result_conditions_when_writing() {
    // [VOP D "Ergebnis VOP-Prüfung Einzeltransaktion"] Abweichender
    // Empfängername M for RVMC without other identifier, N otherwise; Anderes
    // Identifikationsmerkmal N with an actual name (the actual name, first in
    // table order, is reported); Grund RVNA N unless RVNA. Errors in the
    // group name the segment field `result`.
    let name = || Some(an(ACTUAL_NAME));
    let results = [
        (single(VopResult::CloseMatch), EncodeError::Missing { field: "result" }),
        (SingleResult { actual_name: name(), ..single(VopResult::Match) }, EncodeError::NotAllowed { field: "result" }),
        (
            SingleResult {
                actual_name: name(),
                other_identification: Some(an("LEI")),
                ..single(VopResult::CloseMatch)
            },
            EncodeError::NotAllowed { field: "result" },
        ),
        (
            SingleResult { reason: Some(an("Timeout")), ..single(VopResult::NoMatch) },
            EncodeError::NotAllowed { field: "result" },
        ),
    ];
    for (result, error) in results {
        assert_encode_fails(&HivppV1 { vop_id: Some(id("VOPID001")), result: Some(result), ..hivpp() }, error);
    }
}
