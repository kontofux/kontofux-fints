//! Input that is no message at all: [Formals B.7.5.2] "Die Nachricht muss in
//! einzelne Segmente aufgeteilt werden können. Ein Segment muss in einzelne
//! Datenelemente zerlegt werden können." Anything not covered by an
//! enumerated deviation is an error (docs/ARCHITECTURE.md §14.1).

use kontofux_fints::v3::wire::WireError;

use crate::support::wire::parse;

fn refuses(input: &[u8]) -> bool {
    matches!(parse(input), Err(WireError::Syntax { .. }))
}

#[test]
fn empty_input_is_no_message() {
    assert!(refuses(b""));
}

#[test]
fn rejects_an_unterminated_segment() {
    // [Formals H.1.2] every segment ends with "'".
    assert!(refuses(b"HKXYZ:1:1+a'HKXYZ:2:1+b"));
}

#[test]
fn rejects_bytes_after_the_last_segment_that_are_not_white_space() {
    // [ARCHITECTURE §4] every byte is accounted for; only white space is a
    // tolerated deviation.
    assert!(refuses(b"HKXYZ:1:1+a'xyz"));
}

#[test]
fn rejects_an_empty_segment() {
    // [Formals H.1.2] "Jedes Segment wird mit der DEG Segmentkopf eingeleitet."
    assert!(refuses(b"HKXYZ:1:1+a''"));
}

#[test]
fn reports_where_parsing_stopped() {
    // [ARCHITECTURE §15.2] the error names the offset.
    match parse(b"HKXYZ:1:1+a'HKXYZ:0:1'") {
        Err(WireError::Syntax { offset }) => assert!((12..=22).contains(&offset), "offset {offset}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn arbitrary_bytes_never_panic() {
    // [ARCHITECTURE §15.1] the parser never panics on untrusted input.
    let mut generator = crate::support::generate::Generator::new(0x5EED);
    for _ in 0..2_000 {
        let mut input = generator.bytes(64);
        if generator.one_in(2) {
            input.extend_from_slice(b"'");
        }
        let _ = parse(&input);
    }
}
