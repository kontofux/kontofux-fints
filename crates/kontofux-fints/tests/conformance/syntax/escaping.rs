//! [Formals H.1.3] escaping with `?`.

use kontofux_fints::compat::DeviationKind;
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
fn an_escaped_plus_is_data() {
    // [Formals H.1.3] Beispiel 1: "Taschengeld für Hans ?+ Franz"
    let value = second_element(b"HKXYZ:1:1+Taschengeld f\xFCr Hans ?+ Franz'");
    assert_eq!(value, Value::Text(b"Taschengeld f\xFCr Hans + Franz".to_vec()));
}

#[test]
fn an_escaped_escape_character_is_data() {
    // [Formals H.1.3] Beispiel 2: "Ist das so richtig????"
    assert_eq!(second_element(b"HKXYZ:1:1+Ist das so richtig????'"), Value::text("Ist das so richtig??"));
}

#[test]
fn every_syntax_character_can_be_escaped() {
    // [Formals H.1.1] + : ' ? @ are the syntax characters; [H.1.3] all of
    // them are escaped in data.
    assert_eq!(second_element(b"HKXYZ:1:1+a?+b?:c?'d??e?@f'"), Value::text("a+b:c'd?e@f"));
}

#[test]
fn an_escaped_colon_does_not_split_a_group() {
    // [Formals H.1.3] e.g. a URL in HIKOM.
    let message = parse_clean(b"HIKOM:4:4+280:12345678+1+3:https?://bank.example.invalid'");
    let segment = message.segments().next().unwrap();
    assert_eq!(segment.group_count(4), 2);
    assert_eq!(segment.ge(4, 2).map(Value::from), Some(Value::text("https://bank.example.invalid")));
}

#[test]
fn an_escape_character_at_the_end_of_the_input_is_refused() {
    // [Formals H.1.3] the escape character needs a character to escape.
    assert!(matches!(parse(b"HKXYZ:1:1+abc?"), Err(WireError::Syntax { .. })));
}

#[test]
fn an_unescaped_question_mark_before_an_ordinary_character_is_tolerated() {
    // [Formals H.1.3] asks to escape it; it cannot be misread before a
    // character that is no syntax character. [ARCHITECTURE §14.1]
    let (message, deviations) = parse(b"HKXYZ:1:1+Warum? Darum'").unwrap();
    let segment = message.segments().next().unwrap();
    assert_eq!(segment.de(2).map(Value::from), Some(Value::text("Warum? Darum")));
    assert_eq!(deviations.iter().map(|d| d.kind()).collect::<Vec<_>>(), [DeviationKind::UnescapedCharacter]);
}

#[test]
fn an_unescaped_binary_marker_inside_text_is_tolerated() {
    // [Formals H.1.4] binary data starts an element; an '@' inside a text
    // value is unambiguous. [ARCHITECTURE §14.1]
    let (message, deviations) = parse(b"HKXYZ:1:1+info@bank.example.invalid'").unwrap();
    let segment = message.segments().next().unwrap();
    assert_eq!(segment.de(2).map(Value::from), Some(Value::text("info@bank.example.invalid")));
    assert_eq!(deviations.iter().map(|d| d.kind()).collect::<Vec<_>>(), [DeviationKind::UnescapedCharacter]);
}

#[test]
fn the_writer_escapes_every_syntax_character() {
    // [Formals H.1.3] "Die Entwertung hat bei allen einzustellenden Daten,
    // außer bei binären Daten zu erfolgen."
    let mut writer = Writer::new();
    writer.begin_segment(&head("HKXYZ", 1, 1, None)).unwrap();
    writer.next_element().unwrap();
    writer.text(b"Taschengeld f\xFCr Hans + Franz: 'Ist das so richtig??' @home").unwrap();
    writer.end_segment().unwrap();
    assert_wire_eq(
        &writer.into_bytes(),
        // The closing apostrophe of the input is escaped as well: `??` gives
        // `????`, `'` gives `?'`.
        b"HKXYZ:1:1+Taschengeld f\xFCr Hans ?+ Franz?: ?'Ist das so richtig?????' ?@home'",
    );
}

#[test]
fn unescaped_characters_are_reported_once_per_value() {
    // The count of deviations is bounded by the
    // number of values, not by the size of the input.
    let (_, deviations) = parse(b"HKXYZ:1:1+a@@@@b?x?y+c@d'").unwrap();
    assert_eq!(deviations.iter().map(|d| d.kind()).collect::<Vec<_>>(), [DeviationKind::UnescapedCharacter; 2]);
}

#[test]
fn more_deviations_than_the_limit_are_refused() {
    // `Limits::max_deviations` bounds the list; one more makes the
    // message unreadable instead of growing the list with the input.
    let mut limits = kontofux_fints::limits::Limits::default();
    limits = limits.with_max_deviations(2);
    let input = b"HKXYZ:1:1+a@+b@+c@'";
    let result =
        kontofux_fints::v3::wire::parse(input, &limits, &mut kontofux_fints::compat::Deviations::within(&limits));
    let Err(WireError::Limit(limit)) = result else { panic!("expected the deviation limit, got {result:?}") };
    assert_eq!(limit.kind(), kontofux_fints::limits::LimitKind::Deviations);
}
