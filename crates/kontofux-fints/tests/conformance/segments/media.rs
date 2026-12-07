//! [PINTAN C.3.1.1] HKTAB, HITAB and HITABS version 5, [D "TAN-Medium-Liste" #5].

use kontofux_fints::types::{Date, TanMediumName};
use kontofux_fints::v3::segment::pintan::{
    HitabV5, HitabsV5, HktabV5, TanMedium, TanMediumClass, TanMediumKind, TanMediumStatus, TanUsageOption,
};

use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

fn medium(class: TanMediumClass) -> TanMedium {
    TanMedium {
        class,
        status: TanMediumStatus::Active,
        security_function: None,
        card_number: None,
        card_sequence: None,
        card_kind: None,
        account: None,
        valid_from: None,
        valid_until: None,
        list_number: None,
        name: None,
        phone_masked: None,
        phone: None,
        sms_account: None,
        free_tans: None,
        last_used: None,
        activated_on: None,
    }
}

#[test]
fn hktab_asks_for_all_media() {
    // [PINTAN C.3.1.1 a)] TAN-Medium-Art 0 (all), TAN-Medium-Klasse A (all).
    let all = HktabV5 { kind: TanMediumKind::All, class: TanMediumClass::All };
    assert_encodes(&all, 4, None, b"HKTAB:4:5+0+A'");
    assert_decodes(b"HKTAB:4:5+0+A'", &all);
    missing::<HktabV5>(&[(b"HKTAB:4:5+0'", "class"), (b"HKTAB:4:5++A'", "kind")]);
    malformed::<HktabV5>(&[(b"HKTAB:4:5+3+A'", "kind"), (b"HKTAB:4:5+0+X'", "class")]);
}

/// A TAN generator and a phone: the nested `ktv` and `kti` keep all their
/// positions [Formals H.1.2], trailing ones are cut [H.1.5].
const LIST: &[u8] = b"HITAB:4:5:3+1+G:1::1234567890:1:::::::20281231+M:1::::::::::::Mein Handy:?+49***1234'";

#[test]
fn hitab_lists_a_generator_and_a_phone() {
    // [PINTAN C.3.1.1 b)] TAN-Einsatzoption, TAN-Medium-Liste; class G with
    // card number and sequence number, class M with name and masked number.
    let generator = TanMedium {
        card_number: Some(an("1234567890")),
        card_sequence: Some(an("1")),
        valid_until: Some(Date::new(2028, 12, 31).unwrap()),
        ..medium(TanMediumClass::Generator)
    };
    let phone = TanMedium {
        name: Some(TanMediumName::new("Mein Handy").unwrap()),
        phone_masked: Some(an("+49***1234")),
        ..medium(TanMediumClass::Mobile)
    };
    let expected = HitabV5 { usage: TanUsageOption::One, media: vec![generator, phone] };
    assert_decodes(LIST, &expected);
    assert_round_trip::<HitabV5>(LIST);
}

#[test]
fn hitab_without_media() {
    // [PINTAN C.3.1.1 b)] "Darf nur belegt werden, wenn für den Kunden ein
    // TAN-Medium verfügbar / nutzbar ist."
    assert_decodes(b"HITAB:4:5:3+0'", &HitabV5 { usage: TanUsageOption::AllActive, media: vec![] });
    missing::<HitabV5>(&[(b"HITAB:4:5:3'", "usage")]);
    malformed::<HitabV5>(&[(b"HITAB:4:5:3+1+G:5'", "media"), (b"HITAB:4:5:3+3'", "usage")]);
}

#[test]
fn hitabs_has_only_the_general_parameters() {
    // [PINTAN C.3.1.1 c)] "Geschäftsvorfallspezifische Parameter existieren
    // nicht": Maximale Anzahl Aufträge `num ..3`, Anzahl Signaturen
    // mindestens `num 1` (0 to 3), Sicherheitsklasse `code 1` (0 to 4); as in
    // the BPD of tests/vectors/dialogs/anonymous.
    let expected = HitabsV5 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_decodes(b"HITABS:11:5:3+1+1+0'", &expected);
    assert_encodes(&expected, 11, Some(3), b"HITABS:11:5:3+1+1+0'");
    assert_round_trip::<HitabsV5>(b"HITABS:11:5:3+1+1+0'");
}

#[test]
fn hitabs_table() {
    // [PINTAN C.3.1.1 c)] all three elements M; Sicherheitsklasse 0 to 4.
    missing::<HitabsV5>(&[
        (b"HITABS:11:5:3++1+0'", "max_orders"),
        (b"HITABS:11:5:3+1++0'", "min_signatures"),
        (b"HITABS:11:5:3+1+1'", "security_class"),
    ]);
    malformed::<HitabsV5>(&[
        (b"HITABS:11:5:3+1000+1+0'", "max_orders"),
        (b"HITABS:11:5:3+1+12+0'", "min_signatures"),
        (b"HITABS:11:5:3+1+1+5'", "security_class"),
    ]);
}
