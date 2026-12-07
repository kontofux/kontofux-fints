//! The strict writer: one canonical form, and no way to produce something
//! that is not a sequence of segments [ARCHITECTURE §4].

use kontofux_fints::v3::wire::{WireError, Writer};

use super::head;
use crate::support::wire::{assert_wire_eq, parse_clean};

#[test]
fn values_outside_a_segment_are_refused() {
    let mut writer = Writer::new();
    assert_eq!(writer.text(b"x"), Err(WireError::Misuse));
    assert_eq!(writer.binary(b"x"), Err(WireError::Misuse));
    assert_eq!(writer.next_element(), Err(WireError::Misuse));
    assert_eq!(writer.next_group_element(), Err(WireError::Misuse));
    assert_eq!(writer.end_segment(), Err(WireError::Misuse));
    assert!(writer.is_empty());
}

#[test]
fn a_segment_cannot_start_inside_another() {
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    assert_eq!(writer.begin_segment(&head("HKXYZ", 2, 1, None)), Err(WireError::Misuse));
}

#[test]
fn a_value_cannot_be_written_into_the_head() {
    // The head is written by begin_segment only [Formals B.5.1].
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    assert_eq!(writer.text(b"x"), Err(WireError::Misuse));
}

#[test]
fn two_values_at_one_position_are_refused() {
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    writer.next_element().unwrap();
    writer.text(b"a").unwrap();
    assert_eq!(writer.text(b"b"), Err(WireError::Misuse));
}

#[test]
fn the_writer_output_parses_back() {
    // [Formals H.2.2] Saldenabfrage "HKSAL:3:6+1234567::280:10020030+N'"
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKSAL", 3, 6, None)).unwrap();
    writer.next_element().unwrap();
    for (index, value) in [&b"1234567"[..], b"", b"280", b"10020030"].into_iter().enumerate() {
        if index > 0 {
            writer.next_group_element().unwrap();
        }
        writer.text(value).unwrap();
    }
    writer.next_element().unwrap();
    writer.text(b"N").unwrap();
    writer.end_segment().unwrap();
    let bytes = writer.into_bytes();
    assert_wire_eq(&bytes, b"HKSAL:3:6+1234567::280:10020030+N'");
    assert_eq!(parse_clean(&bytes).len(), 1);
}
