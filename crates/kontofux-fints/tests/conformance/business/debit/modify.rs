//! [Messages C.10.2.5.4.4] Änderung terminierter SEPA-Einzellastschriften
//! (HKDSA, HIDSA, HIDSAS) and [Messages C.10.2.6.2.3] of
//! SEPA-Firmeneinzellastschriften (HKBSA, HIBSA, HIBSAS), version 1.

use kontofux_fints::v3::segment::Role;
use kontofux_fints::v3::segment::business::debit::SequenceLeadTimes;
use kontofux_fints::v3::segment::business::debit::modify::{HibsaV1, HibsasV1, HidsaV1, HidsasV1, HkbsaV1, HkdsaV1};

use super::{debit_schema_wire, head, pain_008};
use crate::business::transfer::payments::{account_wire, assert_rows, pain_wire};
use crate::business::values::{kti, pain, segment_row};
use crate::segments::missing;
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

const HKDSA: &[u8] =
    concat!("HKDSA:3:1+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+DEBIT-0001'").as_bytes();

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    assert_rows(&[
        (segment_row::<HkdsaV1>(), "HKDSA", 1, Role::Request),
        (segment_row::<HidsaV1>(), "HIDSA", 1, Role::Response),
        (segment_row::<HidsasV1>(), "HIDSAS", 1, Role::Parameter),
        (segment_row::<HkbsaV1>(), "HKBSA", 1, Role::Request),
        (segment_row::<HibsaV1>(), "HIBSA", 1, Role::Response),
        (segment_row::<HibsasV1>(), "HIBSAS", 1, Role::Parameter),
    ]);
}

#[test]
fn hkdsa_carries_the_whole_new_debit_and_its_order_id() {
    // [Messages C.10.2.5.4.4] "Die Felder sind so zu belegen, wie die …
    // Einzellastschriften nach der Änderung ausgeführt werden soll": kti,
    // SEPA Descriptor, SEPA pain message, Auftragsidentifikation, all M.
    let order = HkdsaV1 { account: kti(), descriptor: pain_008(), document: pain(), order_id: an("DEBIT-0001") };
    assert_encodes(&order, 3, None, HKDSA);
    assert_decodes(HKDSA, &order);
    assert_round_trip::<HkbsaV1>(&[b"HKBSA".as_slice(), &HKDSA[5..]].concat());
    missing::<HkdsaV1>(&[(
        concat!("HKDSA:3:1+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "'").as_bytes(),
        "order_id",
    )]);
}

#[test]
fn hidsa_names_the_new_and_the_old_order_id() {
    // [Messages C.10.2.5.4.4] HIDSA: Auftragsidentifikation M,
    // Auftragsidentifikation alt O: "Falls eine neue Auftragsidentifikation
    // vergeben wurde, ist der lokale Bestand im Kundenprodukt zu
    // aktualisieren."
    let renamed = HidsaV1 { order_id: an("DEBIT-0002"), previous_order_id: Some(an("DEBIT-0001")) };
    assert_encodes(&renamed, 4, Some(3), b"HIDSA:4:1:3+DEBIT-0002+DEBIT-0001'");
    assert_decodes(b"HIDSA:4:1:3+DEBIT-0001'", &HidsaV1 { order_id: an("DEBIT-0001"), previous_order_id: None });
    assert_round_trip::<HibsaV1>(b"HIBSA:4:1:3+B-2+B-1'");
    missing::<HidsaV1>(&[(b"HIDSA:4:1:3'", "order_id")]);
}

#[test]
fn hidsas_names_the_lead_times_per_sequence_type() {
    // [Messages D "Parameter terminierte SEPA-Einzellastschrift ändern"]:
    // the four lead times of FNAL/RCUR and FRST/OOFF.
    let (max_orders, min_signatures, security_class) = head();
    let parameters = HidsasV1 {
        max_orders,
        min_signatures,
        security_class,
        parameters: SequenceLeadTimes {
            min_recurring: num(1),
            max_recurring: num(30),
            min_first: num(1),
            max_first: num(30),
        },
    };
    assert_encodes(&parameters, 27, Some(4), b"HIDSAS:27:1:4+1+1+0+1:30:1:30'");
    assert_round_trip::<HibsasV1>(b"HIBSAS:27:1:4+1+1+0+1:30:1:30'");
}
