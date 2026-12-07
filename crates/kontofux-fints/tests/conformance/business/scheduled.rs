//! [Messages C.10.2.2.1] Terminierte SEPA-Überweisung einreichen: HKCSE,
//! HICSE and HICSES version 1.

use kontofux_fints::v3::segment::business::scheduled::{
    Hicse, HicseV1, Hicses, HicsesV1, Hkcse, HkcseV1, ScheduledTransferParameters,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::transfer::payments::{CASES, account_wire, assert_rows, pain_wire, schema, schema_wire};
use super::values::{PAIN_001, assert_value_round_trip, descriptor, generated, kti, pain, segment_row};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// The canonical order: as HKCCS, the execution date is in the document.
const ORDER: &[u8] = concat!("HKCSE:3:1+", account_wire!(), "+", schema_wire!(), "+", pain_wire!(), "'").as_bytes();
const PARAMETERS: &[u8] = b"HICSES:21:1:4+1+1+0+1:90'";

fn order() -> HkcseV1 {
    HkcseV1 { account: kti(), descriptor: descriptor(PAIN_001), document: pain() }
}

fn parameters(min_lead_days: u64, max_lead_days: u64) -> HicsesV1 {
    HicsesV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ScheduledTransferParameters {
            min_lead_days: num(min_lead_days),
            max_lead_days: num(max_lead_days),
        },
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    // [Messages C.10.2.2.1] "Kennung", "Version", "Sender".
    assert_rows(&[
        (segment_row::<HkcseV1>(), "HKCSE", 1, Role::Request),
        (segment_row::<HicseV1>(), "HICSE", 1, Role::Response),
        (segment_row::<HicsesV1>(), "HICSES", 1, Role::Parameter),
    ]);
}

#[test]
fn hkcse_encodes_canonically() {
    // [Messages C.10.2.2.1] kti, SEPA Descriptor, SEPA pain message: the
    // elements of HKCCS; no date element [C.10.2.2].
    assert_encodes(&order(), 3, None, ORDER);
    assert_decodes(ORDER, &order());
    assert_round_trip::<HkcseV1>(ORDER);
}

#[test]
fn hkcse_table() {
    // [Messages C.10.2.2.1] all three elements M.
    missing::<HkcseV1>(&[
        (concat!("HKCSE:3:1++", schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HKCSE:3:1+", account_wire!(), "++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HKCSE:3:1+", account_wire!(), "+", schema_wire!(), "'").as_bytes(), "document"),
    ]);
    malformed::<HkcseV1>(&[(
        concat!("HKCSE:3:1+", account_wire!(), "+", schema_wire!(), "+<Document/>'").as_bytes(),
        "document",
    )]);
    too_long::<HkcseV1>(format!("HKCSE:3:1+{}+{}+{}'", account_wire!(), "u".repeat(257), pain_wire!()).as_bytes());
}

#[test]
fn hicse_returns_the_order_id() {
    // [Messages C.10.2.2.1] Auftragsidentifikation an ..99 O: "Falls das
    // Kreditinstitut schon bei der Einreichung eine Auftragsidentifikation
    // zurückmelden kann, sollte diese Möglichkeit genutzt werden."
    let confirmed = HicseV1 { order_id: Some(an("SCHED-2026-0001")) };
    assert_encodes(&confirmed, 4, Some(3), b"HICSE:4:1:3+SCHED-2026-0001'");
    assert_decodes(b"HICSE:4:1:3+SCHED-2026-0001'", &confirmed);
    assert_round_trip::<HicseV1>(b"HICSE:4:1:3+SCHED-2026-0001'");
}

#[test]
fn hicse_without_order_id() {
    // [Messages C.10.2.2.1] without an id the client must list the
    // scheduled transfers to learn it; [Formals H.1.5] the empty element is
    // cut.
    assert_decodes(b"HICSE:4:1:3'", &HicseV1 { order_id: None });
    assert_encodes(&HicseV1 { order_id: None }, 4, Some(3), b"HICSE:4:1:3'");
}

#[test]
fn hicse_order_id_is_escaped_and_bounded() {
    // [Formals H.1.3] syntax characters in the id are escaped; an ..99.
    let escaped = HicseV1 { order_id: Some(an("A+B:C'D?E@F")) };
    assert_encodes(&escaped, 4, Some(3), b"HICSE:4:1:3+A?+B?:C?'D??E?@F'");
    too_long::<HicseV1>(format!("HICSE:4:1:3+{}'", "9".repeat(100)).as_bytes());
}

#[test]
fn hicses_names_the_lead_times() {
    // [Messages D "Parameter terminierte SEPA-Überweisung einreichen"]
    // Minimale and Maximale Vorlaufzeit num ..4 M, in calendar days: "Wird
    // hier z.B. "90" eingestellt, kann der Kunde Aufträge für drei Monate im
    // voraus einreichen."
    assert_encodes(&parameters(1, 90), 21, Some(4), PARAMETERS);
    assert_decodes(PARAMETERS, &parameters(1, 90));
    assert_round_trip::<HicsesV1>(PARAMETERS);
}

#[test]
fn hicses_table() {
    // [Formals D.6] the three elements M; [Messages D] both lead times num
    // ..4 M [Formals B.4.1].
    missing::<HicsesV1>(&[
        (b"HICSES:21:1:4++1+0+1:90'", "max_orders"),
        (b"HICSES:21:1:4+1+1+0'", "parameters"),
        (b"HICSES:21:1:4+1+1+0+1'", "parameters"),
        (b"HICSES:21:1:4+1+1+0+:90'", "parameters"),
    ]);
    malformed::<HicsesV1>(&[
        (b"HICSES:21:1:4+1+1+0+1:12345'", "parameters"),
        (b"HICSES:21:1:4+1+1+0+01:90'", "parameters"),
        (b"HICSES:21:1:4+1+1+5+1:90'", "security_class"),
    ]);
}

#[test]
fn hicses_maximum_below_minimum_is_not_written() {
    // [Messages D "Maximale Vorlaufzeit"] "Die maximale Vorlaufzeit muss
    // größer oder gleich der minimalen Vorlaufzeit sein."
    assert_encode_fails(&parameters(10, 9), EncodeError::Invalid { field: "parameters" });
    assert_encodes(&parameters(5, 5), 21, Some(4), b"HICSES:21:1:4+1+1+0+5:5'");
}

fn generated_parameters(generator: &mut Generator) -> HicsesV1 {
    let min = generator.below(10_000) as u64;
    let max = min + generator.below(10_000 - min as usize) as u64;
    parameters(min, max)
}

#[test]
fn generated_scheduled_transfers_survive_encode_and_decode() {
    // [ARCHITECTURE §17] decode(encode(x)) == x.
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let order = HkcseV1 {
            account: generated::kti(&mut generator),
            descriptor: schema(&mut generator),
            document: generated::bytes(&mut generator, 120),
        };
        assert_value_round_trip(&order, seed);
        assert_value_round_trip(&HicseV1 { order_id: generated::optional(&mut generator, generated::an) }, seed);
        assert_value_round_trip(&generated_parameters(&mut generator), seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1] version 1 only.
    assert_eq!((Hkcse::ID, Hkcse::IMPLEMENTED), (HkcseV1::ID, [1].as_slice()));
    assert_eq!((Hicse::ID, Hicse::IMPLEMENTED), (HicseV1::ID, [1].as_slice()));
    assert_eq!((Hicses::ID, Hicses::IMPLEMENTED), (HicsesV1::ID, [1].as_slice()));
}
