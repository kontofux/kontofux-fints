//! [Formals B.7.2] HIRMG, [B.7.3] HIRMS and [G "Rückmeldung"].

use kontofux_fints::compat::DeviationKind;
use kontofux_fints::feedback::{ReturnCode, Scope};
use kontofux_fints::types::ElementRef;
use kontofux_fints::v3::segment::admin::{FeedbackEntry, HirmgV2, HirmsV2};
use kontofux_fints::v3::segment::{EncodeError, SegmentError};

use super::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_round_trip, decode, decode_tolerant};

fn entry(code: u16, element: Option<ElementRef>, text: &str, parameters: &[&str]) -> FeedbackEntry {
    FeedbackEntry {
        code: ReturnCode::new(code).unwrap(),
        element,
        text: Some(an(text)),
        parameters: parameters.iter().map(|parameter| an(parameter)).collect(),
    }
}

#[test]
fn hirmg_examples_decode() {
    // [Formals H.2.2] Rückmeldung zur Gesamtnachricht.
    assert_decodes(
        b"HIRMG:3:2+0010::Nachricht entgegengenommen'",
        &HirmgV2 { feedback: vec![entry(10, None, "Nachricht entgegengenommen", &[])] },
    );
    assert_decodes(
        b"HIRMG:3:2+9110::Unbekannter Nachrichtenaufbau'",
        &HirmgV2 { feedback: vec![entry(9110, None, "Unbekannter Nachrichtenaufbau", &[])] },
    );
}

#[test]
fn hirms_examples_decode_with_their_reference() {
    // [Formals H.2.2] Rückmeldung zu Segmenten; the head's reference names
    // the customer segment [B.7.3].
    let decoded = decode::<HirmsV2>(b"HIRMS:5:2:6+9210:15:Kontonummer existiert nicht'").unwrap();
    assert_eq!(decoded.head.reference, Some(6));
    let element = ElementRef { element: 15, group_element: None };
    assert_eq!(decoded.segment.feedback, [entry(9210, Some(element), "Kontonummer existiert nicht", &[])]);
    assert_round_trip::<HirmsV2>(b"HIRMS:4:2:5+0010::Auftrag entgegengenommen'");
}

#[test]
fn several_return_codes_with_parameters() {
    // [Formals G "Rückmeldung"] up to 99 per segment, up to 10 parameters
    // each; [PINTAN B.8.2] 3920 with the allowed methods as parameters.
    let bytes = b"HIRMS:3:2:4+0020::Auftrag ausgef\xFChrt.+3920::Zugelassene Verfahren.:912:913'";
    let expected = HirmsV2 {
        feedback: vec![
            entry(20, None, "Auftrag ausgeführt.", &[]),
            entry(3920, None, "Zugelassene Verfahren.", &["912", "913"]),
        ],
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HirmsV2>(bytes);
}

#[test]
fn a_group_element_reference_is_kept() {
    // [Formals G "Bezugsdatenelement"] "3,2": group element 2 of element 3.
    let decoded = decode::<HirmsV2>(b"HIRMS:4:2:5+9210:3,2:Datum ung\xFCltig'").unwrap();
    assert_eq!(decoded.segment.feedback[0].element, Some(ElementRef { element: 3, group_element: Some(2) }));
}

#[test]
fn the_rueckmeldung_table() {
    // [Formals G "Rückmeldung"] Rückmeldungscode dig 4 M, Rückmeldungstext
    // an ..80 M, at least one Rückmeldung (M 1..99).
    missing::<HirmgV2>(&[
        (b"HIRMG:3:2'", "feedback"),
        (b"HIRMG:3:2+::Nachricht entgegengenommen'", "feedback"),
        (b"HIRMG:3:2+0010'", "feedback"),
    ]);
    malformed::<HirmgV2>(&[
        (b"HIRMG:3:2+10::Nachricht entgegengenommen'", "feedback"),
        (b"HIRMG:3:2+0010::Text:1:2:3:4:5:6:7:8:9:10:11'", "feedback"),
    ]);
    let long = [b"HIRMG:3:2+0010::".as_slice(), &[b'x'; 81], b"'"].concat();
    too_long::<HirmgV2>(&long);
}

#[test]
fn hirmg_carries_no_element_reference() {
    // [Formals B.7.2] "Das DE Bezugsdatenelement dieser DEG ist nicht zu
    // belegen."
    let entry = entry(9210, Some(ElementRef { element: 3, group_element: None }), "x", &[]);
    assert_encode_fails(&HirmgV2 { feedback: vec![entry] }, EncodeError::NotAllowed { field: "feedback" });
}

#[test]
fn return_codes_become_feedback_of_their_scope() {
    // [Formals B.7.2] whole message; [B.7.3] the referenced segment.
    let hirmg = HirmgV2 { feedback: vec![entry(10, None, "ok", &[])] };
    let scopes: Vec<_> = hirmg.feedback().map(|feedback| feedback.scope()).collect();
    assert_eq!(scopes, [Scope::Message]);
    let hirms = HirmsV2 { feedback: vec![entry(3920, None, "Verfahren", &["912"])] };
    let feedback: Vec<_> = hirms.feedback(4).collect();
    assert_eq!(feedback[0].scope(), Scope::Segment { number: 4 });
    assert_eq!(feedback[0].parameters(), ["912"]);
    assert_eq!(feedback[0].text(), "Verfahren");
}

#[test]
fn utf_8_text_from_a_bank_is_read_as_a_deviation() {
    // [Formals B.1] the character set is ISO 8859; some banks send their
    // texts in UTF-8. [ARCHITECTURE §14.1] the deviation `Utf8InText`: an
    // error in `Strict` mode, read as UTF-8 and reported in `Tolerant` mode.
    let bytes = b"HIRMS:3:2:4+0020::Auftrag ausgef\xC3\xBChrt.'";
    match decode::<HirmsV2>(bytes) {
        Err(SegmentError::Deviation(deviation)) => assert_eq!(deviation.kind(), DeviationKind::Utf8InText),
        other => panic!("strict mode gave {other:?}"),
    }
    let (result, deviations) = decode_tolerant::<HirmsV2>(bytes);
    let decoded = result.unwrap_or_else(|error| panic!("tolerant mode gave {error:?}"));
    assert_eq!(decoded.segment.feedback, [entry(20, None, "Auftrag ausgeführt.", &[])]);
    let kinds: Vec<_> = deviations.iter().map(|deviation| deviation.kind()).collect();
    assert_eq!(kinds, [DeviationKind::Utf8InText]);
}
