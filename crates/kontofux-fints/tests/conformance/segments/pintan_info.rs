//! [PINTAN B.8.1] HIPINS.

use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::pintan::{HipinsV1, PinTanParameters, PinTanTransaction};

use super::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_round_trip, num, sid};

const EXAMPLE: &[u8] =
    b"HIPINS:4:1:5+1+1+0+5:6:6:Kunden-Nr aus dem TAN-Brief::HKCCS:J:HKKAN:N:HKSAL:J:HKPAE:J:HKTLA:J:HKTLF:J'";

#[test]
fn hipins_example_decodes() {
    // [PINTAN B.8.1] Beispiel: PIN 5 to 6, TAN 6, a text for the user id, no
    // text for the customer id, six transactions.
    let transaction = |id, tan_required| PinTanTransaction { segment: sid(id), tan_required };
    let expected = HipinsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: PinTanParameters {
            min_pin_len: Some(num(5)),
            max_pin_len: Some(num(6)),
            max_tan_len: Some(num(6)),
            user_id_text: Some(an("Kunden-Nr aus dem TAN-Brief")),
            customer_id_text: None,
            transactions: vec![
                transaction("HKCCS", true),
                transaction("HKKAN", false),
                transaction("HKSAL", true),
                transaction("HKPAE", true),
                transaction("HKTLA", true),
                transaction("HKTLF", true),
            ],
        },
    };
    assert_decodes(EXAMPLE, &expected);
    assert_round_trip::<HipinsV1>(EXAMPLE);
}

#[test]
fn hipins_untruncated_example_decodes_the_same() {
    // [PINTAN F.2.2] "...HKPAE:J:'" ends with an empty group element
    // [Formals H.1.5].
    let decoded =
        crate::support::segments::decode::<HipinsV1>(b"HIPINS:14:1:4+1+1+0+5:6:6:Kunden-Nr::HKCCS:J:HKPAE:J:'")
            .unwrap();
    assert_eq!(decoded.segment.parameters.transactions.len(), 2);
}

#[test]
fn hipins_table() {
    // [Formals D.6] the three elements of every parameter segment are M;
    // [PINTAN D] TAN erforderlich jn M.
    missing::<HipinsV1>(&[
        (b"HIPINS:4:1:5++1+0+5:6:6'", "max_orders"),
        (b"HIPINS:4:1:5+1++0+5:6:6'", "min_signatures"),
        (b"HIPINS:4:1:5+1+1++5:6:6'", "security_class"),
        (b"HIPINS:4:1:5+1+1+0+5:6:6:::HKCCS'", "parameters"),
    ]);
    malformed::<HipinsV1>(&[
        (b"HIPINS:4:1:5+1+1+5+5:6:6'", "security_class"),
        (b"HIPINS:4:1:5+1+1+0+5:6:6:::HKCCS:X'", "parameters"),
        (b"HIPINS:4:1:5+1+12+0+5:6:6'", "min_signatures"),
    ]);
}
