//! [Formals H.1.4] binary data: `@len@` followed by `len` raw bytes.

use kontofux_fints::v3::wire::{WireError, Writer};

use super::head;
use crate::support::wire::{Value, assert_wire_eq, parse, parse_clean};

/// The value of data element 2 of a one-segment message.
fn second_element(input: &[u8]) -> Value {
    let message = parse_clean(input);
    let segment = message.segments().next().unwrap();
    Value::from(segment.de(2).unwrap())
}

#[test]
fn syntax_characters_in_binary_data_are_not_interpreted() {
    // [Formals H.1.4] "Syntaxzeichen, die in binären Daten auftreten, dürfen
    // nicht als solche interpretiert werden."
    assert_eq!(second_element(b"HKXYZ:1:1+@6@a+b:'?'"), Value::Binary(b"a+b:'?".to_vec()));
}

#[test]
fn the_length_counts_bytes() {
    // [Formals H.1.4] "Die Länge wird angegeben in Byte (nicht die Länge der
    // darstellbaren Zeichen)."
    assert_eq!(second_element(b"HKXYZ:1:1+@2@\xC3\xBC'"), Value::Binary(vec![0xC3, 0xBC]));
}

#[test]
fn binary_data_may_contain_any_byte() {
    // [Formals H.1.4] transparent data (B.3.4) are taken as they are.
    let all: Vec<u8> = (0..=255).collect();
    let input = [b"HKXYZ:1:1+@256@".as_slice(), &all, b"+x'"].concat();
    let message = parse_clean(&input);
    let segment = message.segments().next().unwrap();
    assert_eq!(segment.de(2).map(Value::from), Some(Value::Binary(all)));
    assert_eq!(segment.de(3).map(Value::from), Some(Value::text("x")));
}

#[test]
fn rejects_binary_length_beyond_message_end() {
    // [ARCHITECTURE §4] "@len@ is validated against the remaining input".
    assert!(matches!(parse(b"HKXYZ:1:1+@10@abc'"), Err(WireError::Syntax { .. })));
}

#[test]
fn rejects_a_length_that_is_not_a_decimal_number() {
    // [Formals H.1.4] "@<Länge>@"
    for input in [b"HKXYZ:1:1+@1x@a'".as_slice(), b"HKXYZ:1:1+@@a'", b"HKXYZ:1:1+@-1@a'"] {
        assert!(matches!(parse(input), Err(WireError::Syntax { .. })), "{}", String::from_utf8_lossy(input));
    }
}

#[test]
fn rejects_a_length_without_closing_marker() {
    // [Formals H.1.4]
    assert!(matches!(parse(b"HKXYZ:1:1+@12"), Err(WireError::Syntax { .. })));
}

#[test]
fn rejects_binary_data_not_followed_by_a_separator() {
    // [Formals H.1.4] "...+DE+@<Länge>@<Binärdaten>+DE..." The element ends
    // with the data; 2 bytes announced, 3 present.
    assert!(matches!(parse(b"HKXYZ:1:1+@2@abc'"), Err(WireError::Syntax { .. })));
}

#[test]
fn a_hostile_length_is_refused_without_reserving_memory() {
    // [ARCHITECTURE §4] a length above the input cannot reserve memory; one
    // that does not even fit a number is refused the same way.
    for input in [b"HKXYZ:1:1+@4294967296@x'".as_slice(), b"HKXYZ:1:1+@99999999999999999999999@x'"] {
        let result = parse(input);
        assert!(
            matches!(result, Err(WireError::Syntax { .. } | WireError::Limit(_))),
            "{result:?} for {}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn the_writer_prefixes_binary_data_with_its_length() {
    // [Formals H.1.4] no escaping inside binary data.
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    writer.next_element().unwrap();
    writer.binary(b"a+b'?\xFC").unwrap();
    writer.end_segment().unwrap();
    assert_wire_eq(&writer.into_bytes(), b"HKXYZ:1:1+@6@a+b'?\xFC'");
}

#[test]
fn a_zero_length_binary_value_is_present_and_empty() {
    // [Formals H.1.4] the length counts bytes and sets no minimum: `@0@` is
    // a binary value without bytes, not an omitted element [H.1.5]. A bank
    // may send it, e.g. for an empty statement.
    assert_eq!(second_element(b"HKXYZ:1:1+@0@+x'"), Value::Binary(Vec::new()));
    assert_eq!(second_element(b"HKXYZ:1:1+@0@'"), Value::Binary(Vec::new()));
}
