//! [Formals C.3.2.5] HIKIM version 2: the bank's free-text message to the
//! customer in the answer to a dialog initialisation.

use kontofux_fints::v3::segment::admin::HikimV2;
use kontofux_fints::v3::segment::element::Txt;

use super::{missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip};

fn text(value: &str) -> Txt<2048> {
    Txt::new(value).unwrap()
}

#[test]
fn hikim_example_of_the_specification() {
    // [Formals H "Beispiele", Kreditinstitutsmeldung] "HIKIM:10:2+ec-Karte+Ihre
    // neue ec-Karte liegt zur Abholung bereit.'" (one line here).
    let bytes: &[u8] = b"HIKIM:10:2+ec-Karte+Ihre neue ec-Karte liegt zur Abholung bereit.'";
    let expected = HikimV2 { subject: an("ec-Karte"), text: text("Ihre neue ec-Karte liegt zur Abholung bereit.") };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HikimV2>(bytes);
}

#[test]
fn hikim_keeps_line_breaks_and_blanks() {
    // [Formals C.3.2.5] Freitextmeldung `txt ..2048`: line breaks allowed
    // [B.4.2]; "Die Daten dürfen nicht um führende oder nachfolgende
    // Leerzeichen gekürzt werden."
    let message = HikimV2 { subject: an("Wartung"), text: text("  Am 5.12.:\r\nkein Zugang?  ") };
    assert_encodes(&message, 11, None, b"HIKIM:11:2+Wartung+  Am 5.12.?:\r\nkein Zugang??  '");
    assert_round_trip::<HikimV2>(b"HIKIM:11:2+Wartung+  Am 5.12.?:\r\nkein Zugang??  '");
}

#[test]
fn hikim_table() {
    // [Formals C.3.2.5] Betreff `an ..35` M, Freitextmeldung `txt ..2048` M.
    missing::<HikimV2>(&[(b"HIKIM:10:2++Text'", "subject"), (b"HIKIM:10:2+Betreff'", "text")]);
    too_long::<HikimV2>(format!("HIKIM:10:2+{}+Text'", "B".repeat(36)).as_bytes());
    too_long::<HikimV2>(format!("HIKIM:10:2+Betreff+{}'", "T".repeat(2049)).as_bytes());
}
