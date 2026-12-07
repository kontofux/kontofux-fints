//! [Formals H.1.5] omission of data structures: empty optional elements keep
//! their separator unless only empty elements follow, in which case they may
//! be cut. Both forms are accepted; the writer cuts.

use kontofux_fints::v3::wire::Writer;

use super::head;
use crate::support::wire::{Tree, assert_wire_eq, parse_clean, texts, tree};

/// The tree of the only segment of `input`.
fn only_segment(input: &[u8]) -> Tree {
    let message = parse_clean(input);
    let segment = message.segments().next().unwrap();
    tree(&segment)
}

const HEAD: &[&str] = &["HKXYZ", "1", "1"];

#[test]
fn omitted_elements_keep_their_separators() {
    // [Formals H.1.5] Beispiel 1: "Segmentkopf+DE+DE+++DE+DE+DE'": DE 3 and 4
    // after the head are omitted.
    let expected = texts(&[HEAD, &["a"], &["b"], &[], &[], &["e"], &["f"], &["g"]]);
    assert_eq!(only_segment(b"HKXYZ:1:1+a+b+++e+f+g'"), expected);
}

#[test]
fn truncated_and_untruncated_elements_are_equivalent() {
    // [Formals H.1.5] Beispiel 2 and the note: "sollte das empfangende System
    // sowohl die abgeschnittene als auch die nicht abgeschnittene Variante
    // entgegennehmen".
    let truncated = only_segment(b"HKXYZ:1:1+a+b+++e'");
    assert_eq!(truncated, texts(&[HEAD, &["a"], &["b"], &[], &[], &["e"]]));
    assert_eq!(only_segment(b"HKXYZ:1:1+a+b+++e++'"), truncated);
}

#[test]
fn omitted_group_elements_keep_their_separators() {
    // [Formals H.1.5] Beispiel 3: "Segmentkopf+DE+GD:GD+GD:::GD'"
    let expected = texts(&[HEAD, &["a"], &["b", "c"], &["d", "", "", "g"]]);
    assert_eq!(only_segment(b"HKXYZ:1:1+a+b:c+d:::g'"), expected);
}

#[test]
fn truncated_and_untruncated_group_elements_are_equivalent() {
    // [Formals H.1.5] Beispiel 4: "Segmentkopf+DE+GD+GD'" continues Beispiel 3
    // with the last group elements cut.
    let truncated = only_segment(b"HKXYZ:1:1+a+b+d'");
    assert_eq!(truncated, texts(&[HEAD, &["a"], &["b"], &["d"]]));
    assert_eq!(only_segment(b"HKXYZ:1:1+a+b:+d:::'"), truncated);
}

#[test]
fn element_counts_ignore_trailing_empty_elements() {
    // [Formals H.1.5] the count of a truncated and an untruncated form agree.
    let message = parse_clean(b"HKXYZ:1:1+a+b:+d:::++'HKXYZ:2:1+a+b+d'");
    let counts: Vec<_> = message.segments().map(|segment| (segment.element_count(), segment.group_count(3))).collect();
    assert_eq!(counts, [(4, 1), (4, 1)]);
}

#[test]
fn the_writer_cuts_trailing_empty_elements_and_group_elements() {
    // [Formals H.1.5] Beispiele 2 and 4: the canonical form is the cut one.
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    for value in [&b"a"[..], b"b", b"", b"", b"e", b"", b""] {
        writer.next_element().unwrap();
        writer.text(value).unwrap();
    }
    writer.end_segment().unwrap();
    writer.begin_segment(&head("HKXYZ", 2, 1, None)).unwrap();
    writer.next_element().unwrap();
    writer.text(b"a").unwrap();
    writer.next_element().unwrap();
    for value in [&b"b"[..], b"", b"", b"g", b"", b""] {
        writer.text(value).unwrap();
        writer.next_group_element().unwrap();
    }
    writer.end_segment().unwrap();
    assert_wire_eq(&writer.into_bytes(), b"HKXYZ:1:1+a+b+++e'HKXYZ:2:1+a+b:::g'");
}

#[test]
fn the_writer_keeps_separators_before_a_value() {
    // [Formals H.1.5] Beispiele 1 and 3.
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    writer.next_element().unwrap();
    writer.next_element().unwrap();
    writer.next_group_element().unwrap();
    writer.text(b"x").unwrap();
    writer.end_segment().unwrap();
    assert_wire_eq(&writer.into_bytes(), b"HKXYZ:1:1++:x'");
}

#[test]
fn a_segment_without_data_elements_is_its_head() {
    // [Formals H.1.2] "Segmentkopf+DE+...+DE'" with every DE omitted.
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKKOM", 2, 4, None)).unwrap();
    writer.next_element().unwrap();
    writer.end_segment().unwrap();
    assert_wire_eq(&writer.into_bytes(), b"HKKOM:2:4'");
}
