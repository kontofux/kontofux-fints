//! [Formals B.5.1, G "Segmentkopf"] the segment head:
//! Segmentkennung (`an ..6`) : Segmentnummer (`num ..3`, >= 1) :
//! Segmentversion (`num ..3`) [: Bezugssegment (`num ..3`, >= 1, bank
//! messages only)].

use kontofux_fints::types::SegmentId;
use kontofux_fints::v3::wire::{SegmentHead, WireError, Writer};

use super::head;
use crate::support::wire::{assert_wire_eq, parse, parse_clean};

fn head_of(input: &[u8]) -> SegmentHead {
    *parse_clean(input).segments().next().unwrap().head()
}

#[test]
fn a_customer_segment_head_has_identifier_number_and_version() {
    // [Formals H.2.2] Dialogende: "HKEND:11:1+4711'"
    let expected = SegmentHead { id: SegmentId::from_static("HKEND"), number: 11, version: 1, reference: None };
    assert_eq!(head_of(b"HKEND:11:1+4711'"), expected);
}

#[test]
fn a_bank_segment_head_may_name_the_segment_it_refers_to() {
    // [Formals H.2.2] Rückmeldung zu Segmenten: "HIRMS:4:2:5+0010::Auftrag
    // entgegengenommen'"
    let expected = SegmentHead { id: SegmentId::from_static("HIRMS"), number: 4, version: 2, reference: Some(5) };
    assert_eq!(head_of(b"HIRMS:4:2:5+0010::Auftrag entgegengenommen'"), expected);
}

#[test]
fn the_encryption_envelope_numbers_parse() {
    // [Formals B.8] HNVSK 998 and HNVSD 999 fit `num ..3`.
    let message = parse_clean(b"HNVSK:998:3+x'HNVSD:999:1+@2@ab'");
    let numbers: Vec<_> = message.segments().map(|segment| segment.head().number).collect();
    assert_eq!(numbers, [998, 999]);
}

#[test]
fn malformed_heads_are_refused() {
    // [Formals G "Segmentkopf"]
    let cases: &[(&[u8], &str)] = &[
        (b"hkend:1:1+x'", "identifier in lower case"),
        (b"HKENDXX:1:1+x'", "identifier longer than 6"),
        (b"HK:1:1+x'", "identifier shorter than 3"),
        (b"HKEND:1+x'", "no version"),
        (b"HKEND+x'", "no number"),
        (b"HKEND:0:1+x'", "number 0"),
        (b"HKEND:x:1+x'", "number not numeric"),
        (b"HKEND:1234:1+x'", "number longer than 3 digits"),
        (b"HKEND:1:1234+x'", "version longer than 3 digits"),
        (b"HKEND:1:y+x'", "version not numeric"),
        (b"HIRMS:1:2:0+x'", "reference 0"),
        (b"HIRMS:1:2:3:4+x'", "a fifth head element"),
        (b"HKEND:@1@1:1+x'", "binary data in the head"),
        (b"+x'", "no head"),
    ];
    for (input, case) in cases {
        assert!(matches!(parse(input), Err(WireError::Syntax { .. })), "{case}");
    }
}

#[test]
fn the_writer_writes_the_head() {
    // [Formals B.5.1]
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKEND", 11, 1, None)).unwrap();
    writer.next_element().unwrap();
    writer.text(b"4711").unwrap();
    writer.end_segment().unwrap();
    writer.begin_segment(&head("HIRMS", 4, 2, Some(5))).unwrap();
    writer.next_element().unwrap();
    for value in [&b"0010"[..], b"", b"Auftrag entgegengenommen"] {
        writer.text(value).unwrap();
        writer.next_group_element().unwrap();
    }
    writer.end_segment().unwrap();
    assert_wire_eq(&writer.into_bytes(), b"HKEND:11:1+4711'HIRMS:4:2:5+0010::Auftrag entgegengenommen'");
}
