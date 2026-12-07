//! [Formals H.1.1, H.1.2] data elements, groups, segments and messages, and
//! the examples of [Formals H.2.1].

use kontofux_fints::compat::DeviationKind;

use crate::support::wire::{Value, parse, parse_clean, texts, tree};

#[test]
fn data_elements_are_separated_by_plus() {
    // [Formals H.1.2] "...+DE+DE+DE+..."
    let message = parse_clean(b"HKXYZ:1:1+a+b+c'");
    let segment = message.segments().next().unwrap();
    assert_eq!(tree(&segment), texts(&[&["HKXYZ", "1", "1"], &["a"], &["b"], &["c"]]));
}

#[test]
fn group_elements_are_separated_by_colon() {
    // [Formals H.1.2] "...+DE+DE:DE:DE:DE+DE+..."
    let message = parse_clean(b"HKXYZ:1:1+a+b:c:d:e+f'");
    let segment = message.segments().next().unwrap();
    assert_eq!(tree(&segment), texts(&[&["HKXYZ", "1", "1"], &["a"], &["b", "c", "d", "e"], &["f"]]));
}

#[test]
fn the_head_is_data_element_one() {
    // [Formals H.1.2] "Segmentkopf+DE+DE+...+DE'", [Formals B.5.1]
    let message = parse_clean(b"HKEND:11:1+4711'");
    let segment = message.segments().next().unwrap();
    assert_eq!(segment.de(1).map(Value::from), Some(Value::text("HKEND")));
    assert_eq!(segment.ge(1, 2).map(Value::from), Some(Value::text("11")));
    assert_eq!(segment.de(2).map(Value::from), Some(Value::text("4711")));
}

#[test]
fn every_segment_ends_with_an_apostrophe() {
    // [Formals H.1.2] "Das Ende eines Segmentes wird stets durch das
    // Segmentende-Zeichen (') signalisiert."
    let message = parse_clean(b"HKAAA:1:1+a'HKBBB:2:1+b'HKCCC:3:1'");
    let ids: Vec<_> = message.segments().map(|segment| segment.head().id.as_str().to_owned()).collect();
    assert_eq!(ids, ["HKAAA", "HKBBB", "HKCCC"]);
}

#[test]
fn segment_spans_account_for_every_byte() {
    // [ARCHITECTURE §4] lossless: the spans are contiguous and cover the input.
    let input: &[u8] = b"HKAAA:1:1+a:b'HKBBB:2:1+@3@x'y+c'HKCCC:3:1'";
    let message = parse_clean(input);
    let joined: Vec<u8> = message.segments().flat_map(|segment| segment.as_bytes().to_vec()).collect();
    assert_eq!(joined, input);
    assert!(message.trailing().is_empty());
    let spans: Vec<_> = message.segments().map(|segment| segment.as_bytes()).collect();
    assert_eq!(spans, [b"HKAAA:1:1+a:b'".as_slice(), b"HKBBB:2:1+@3@x'y+c'", b"HKCCC:3:1'"]);
}

#[test]
fn trailing_white_space_is_tolerated_and_reported() {
    // [ARCHITECTURE §14.1] TrailingBytes; [ARCHITECTURE §4] every byte is
    // accounted for.
    let input = b"HKAAA:1:1+a'\r\n";
    let (message, deviations) = parse(input).unwrap();
    assert_eq!(message.trailing(), b"\r\n");
    assert_eq!(message.len(), 1);
    assert_eq!(deviations.iter().map(|deviation| deviation.kind()).collect::<Vec<_>>(), [DeviationKind::TrailingBytes]);
}

#[test]
fn a_nested_group_is_read_as_consecutive_group_elements() {
    // [Formals H.1.2] Sonderfall: MVE "Saldo" inside a DEG:
    // "Girokonto:C:1000,:EUR:20020701::Beschreibung"
    let message = parse_clean(b"HKXYZ:1:1+Girokonto:C:1000,:EUR:20020701::Beschreibung'");
    let segment = message.segments().next().unwrap();
    let expected = texts(&[&["HKXYZ", "1", "1"], &["Girokonto", "C", "1000,", "EUR", "20020701", "", "Beschreibung"]]);
    assert_eq!(tree(&segment), expected);
}

#[test]
fn repeated_optional_elements_keep_their_positions() {
    // [Formals H.1.2] Sonderfall: DE1 (O, 5) and DE2 (O, 4), each used twice:
    // "<Segmentkopf>+DE1+DE1++++DE2+DE2'"
    let message = parse_clean(b"HKXYZ:1:1+DE1+DE1++++DE2+DE2'");
    let segment = message.segments().next().unwrap();
    let expected = texts(&[&["HKXYZ", "1", "1"], &["DE1"], &["DE1"], &[], &[], &[], &["DE2"], &["DE2"]]);
    assert_eq!(tree(&segment), expected);
}

#[test]
fn the_data_element_group_examples_parse() {
    // [Formals H.2.1] Adresse, Betrag, Hashalgorithmus, Kontoverbindung,
    // Kreditinstitutskennung, Saldo, Signaturalgorithmus.
    let cases: &[(&[u8], &[&str])] = &[
        (
            b"Ernst M\xFCller::Bahnhofstr. 17:12345:Berlin:280:030/1234-567",
            &["Ernst M\u{FC}ller", "", "Bahnhofstr. 17", "12345", "Berlin", "280", "030/1234-567"],
        ),
        (b"4567,89:EUR", &["4567,89", "EUR"]),
        (b"1:999:1", &["1", "999", "1"]),
        (b"1234567:EUR:280:10020030", &["1234567", "EUR", "280", "10020030"]),
        (b"280:10020030", &["280", "10020030"]),
        (b"C:1000,:EUR:20020710:123015", &["C", "1000,", "EUR", "20020710", "123015"]),
        (b"6:10:16", &["6", "10", "16"]),
    ];
    for (group, expected) in cases {
        let input = [b"HKXYZ:1:1+".as_slice(), group, b"'"].concat();
        let message = parse_clean(&input);
        let segment = message.segments().next().unwrap();
        let values: Vec<_> = (1..=segment.group_count(2)).map(|n| segment.ge(2, n).map(Value::from)).collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|text| (!text.is_empty()).then(|| Value::Text(kontofux_fints::text::to_latin1(text).unwrap())))
            .collect();
        assert_eq!(values, expected, "{}", String::from_utf8_lossy(group));
    }
}

#[test]
fn binary_data_inside_a_group_is_one_group_element() {
    // [Formals H.2.1] Verschlüsselungsalgorithmus "2:2:13:@96@<chiffrierter
    // Schlüssel>:6:1", here with 8 bytes.
    let message = parse_clean(b"HKXYZ:1:1+2:2:13:@8@\x00:+'?@\x00\x00:6:1'");
    let segment = message.segments().next().unwrap();
    assert_eq!(segment.group_count(2), 6);
    assert_eq!(segment.ge(2, 4).map(Value::from), Some(Value::Binary(b"\x00:+'?@\x00\x00".to_vec())));
    assert_eq!(segment.ge(2, 5).map(Value::from), Some(Value::text("6")));
}
