//! [Formals B.5.2] HNHBK, [B.5.3] HNHBS, [C.3.1.2] HKIDN, [C.3.1.3] HKVVB,
//! [C.8.1.2] HKSYN, [C.8.2.2] HISYN, [C.4.2.2] HKEND.

use kontofux_fints::types::{Language, ProductId};
use kontofux_fints::v3::segment::admin::{
    HisynV4, HkendV1, HkidnV2, HksynV3, HkvvbV3, HnhbkV3, HnhbsV1, MessageReference, MessageSize, SyncMode,
    SystemStatus,
};
use kontofux_fints::v3::segment::{EncodeError, SegmentError};

use super::{malformed, missing, too_long};
use crate::support::segments::{
    an, assert_decodes, assert_encode_fails, assert_encodes, assert_rejects, assert_round_trip, customer, decode,
    dialog, kik, num, system,
};

fn hnhbk_bank() -> HnhbkV3 {
    HnhbkV3 {
        size: MessageSize::new(319).unwrap(),
        protocol: num(300),
        dialog_id: dialog("4711"),
        number: num(3),
        reference: Some(MessageReference { dialog_id: dialog("4711"), number: num(3) }),
    }
}

#[test]
fn hnhbk_example_decodes() {
    // [Formals H.2.2] Nachrichtenkopf.
    assert_decodes(b"HNHBK:1:3+000000000319+300+4711+3+4711:3'", &hnhbk_bank());
    assert_round_trip::<HnhbkV3>(b"HNHBK:1:3+000000000319+300+4711+3+4711:3'");
}

#[test]
fn hnhbk_of_a_customer_message_has_no_reference() {
    // [PINTAN F.2.2] "HNHBK:1:3+000000000323+300+0+1'"; [Formals B.5.2]
    // Bezugsnachricht N in customer messages.
    let decoded = decode::<HnhbkV3>(b"HNHBK:1:3+000000000323+300+0+1'").unwrap();
    assert_eq!(decoded.segment.reference, None);
    assert_eq!(decoded.segment.dialog_id, dialog("0"));
    assert_encodes(&decoded.segment, 1, None, b"HNHBK:1:3+000000000323+300+0+1'");
}

#[test]
fn hnhbk_mandatory_elements() {
    // [Formals B.5.2] Nachrichtengröße, HBCI-Version, Dialog-ID,
    // Nachrichtennummer: M.
    missing::<HnhbkV3>(&[
        (b"HNHBK:1:3++300+0+1'", "size"),
        (b"HNHBK:1:3+000000000323++0+1'", "protocol"),
        (b"HNHBK:1:3+000000000323+300++1'", "dialog_id"),
        (b"HNHBK:1:3+000000000323+300+0'", "number"),
    ]);
}

#[test]
fn hnhbk_formats() {
    // [Formals B.5.2] size dig 12 (fixed), version num ..3, number num ..4 > 0.
    malformed::<HnhbkV3>(&[
        (b"HNHBK:1:3+323+300+0+1'", "size"),
        (b"HNHBK:1:3+000000000323+3000+0+1'", "protocol"),
        (b"HNHBK:1:3+000000000323+300+0+0'", "number"),
        (b"HNHBK:1:3+000000000323+300+0+10000'", "number"),
    ]);
}

#[test]
fn hnhbk_message_number_zero_is_not_written() {
    // [Formals B.5.2] Nachrichtennummer > 0.
    let head = HnhbkV3 { number: num(0), reference: None, ..hnhbk_bank() };
    assert_encode_fails(&head, EncodeError::Invalid { field: "number" });
}

#[test]
fn hnhbs_example_decodes() {
    // [Formals H.2.2] Nachrichtenabschluss "HNHBS:5:1+3'".
    assert_decodes(b"HNHBS:5:1+3'", &HnhbsV1 { number: num(3) });
    assert_round_trip::<HnhbsV1>(b"HNHBS:5:1+3'");
    missing::<HnhbsV1>(&[(b"HNHBS:5:1'", "number")]);
    malformed::<HnhbsV1>(&[(b"HNHBS:5:1+0'", "number")]);
}

fn hkidn_example() -> HkidnV2 {
    HkidnV2 {
        bank: kik("10020030"),
        customer: customer("12345"),
        system_id: system("2"),
        system_status: SystemStatus::Required,
    }
}

#[test]
fn hkidn_example_decodes() {
    // [Formals H.2.2] Identifikation "HKIDN:5:2+280:10020030+12345+2+1'".
    assert_decodes(b"HKIDN:5:2+280:10020030+12345+2+1'", &hkidn_example());
    assert_encodes(&hkidn_example(), 5, None, b"HKIDN:5:2+280:10020030+12345+2+1'");
}

#[test]
fn hkidn_of_anonymous_access() {
    // [Formals C.5.1] Kunden-ID 9999999999, Kundensystem-ID 0, Status 0.
    let anonymous = HkidnV2 {
        bank: kik("12345678"),
        customer: customer("9999999999"),
        system_id: system("0"),
        system_status: SystemStatus::NotRequired,
    };
    assert_decodes(b"HKIDN:2:2+280:12345678+9999999999+0+0'", &anonymous);
}

#[test]
fn hkidn_table() {
    // [Formals C.3.1.2] all four elements M; Kundensystem-Status code 0, 1.
    missing::<HkidnV2>(&[
        (b"HKIDN:5:2++12345+2+1'", "bank"),
        (b"HKIDN:5:2+280:10020030++2+1'", "customer"),
        (b"HKIDN:5:2+280:10020030+12345++1'", "system_id"),
        (b"HKIDN:5:2+280:10020030+12345+2'", "system_status"),
    ]);
    malformed::<HkidnV2>(&[
        (b"HKIDN:5:2+280:10020030+12345+2+2'", "system_status"),
        (b"HKIDN:5:2+28:10020030+12345+2+1'", "bank"),
    ]);
    too_long::<HkidnV2>(b"HKIDN:5:2+280:10020030+1234567890123456789012345678901+2+1'");
}

fn hkvvb_example() -> HkvvbV3 {
    HkvvbV3 {
        bpd_version: num(2),
        upd_version: num(3),
        language: Language::German,
        product: ProductId::new("Homebanking Plus").unwrap(),
        product_version: an("3.0"),
    }
}

#[test]
fn hkvvb_example_decodes() {
    // [Formals H.2.2] Verarbeitungsvorbereitung "HKVVB:7:2+2+3+1+Homebanking
    // Plus+3.0'". The example's head says version 2; the elements are those
    // of version 3 [Formals C.3.1.3].
    assert_decodes(b"HKVVB:7:3+2+3+1+Homebanking Plus+3.0'", &hkvvb_example());
    assert_round_trip::<HkvvbV3>(b"HKVVB:7:3+2+3+1+Homebanking Plus+3.0'");
}

#[test]
fn another_version_is_another_segment() {
    // [Formals B.5.1] identifier and version identify the format.
    assert_rejects::<HkvvbV3>(b"HKVVB:7:2+2+3+1+Homebanking Plus+3.0'", SegmentError::WrongSegment);
    assert_rejects::<HkendV1>(b"HKXYZ:11:1+4711'", SegmentError::WrongSegment);
}

#[test]
fn hkvvb_table() {
    // [Formals C.3.1.3] all M; BPD/UPD num ..3, Dialogsprache code 0-3,
    // Produktbezeichnung an ..25, Produktversion an ..5.
    missing::<HkvvbV3>(&[
        (b"HKVVB:7:3++3+1+Homebanking Plus+3.0'", "bpd_version"),
        (b"HKVVB:7:3+2++1+Homebanking Plus+3.0'", "upd_version"),
        (b"HKVVB:7:3+2+3++Homebanking Plus+3.0'", "language"),
        (b"HKVVB:7:3+2+3+1++3.0'", "product"),
        (b"HKVVB:7:3+2+3+1+Homebanking Plus'", "product_version"),
    ]);
    malformed::<HkvvbV3>(&[
        (b"HKVVB:7:3+1000+3+1+Homebanking Plus+3.0'", "bpd_version"),
        (b"HKVVB:7:3+2+3+4+Homebanking Plus+3.0'", "language"),
    ]);
    too_long::<HkvvbV3>(b"HKVVB:7:3+2+3+1+Homebanking Plus+3.0.10'");
    too_long::<HkvvbV3>(b"HKVVB:7:3+2+3+1+ABCDEFGHIJKLMNOPQRSTUVWXYZ+3.0'");
}

#[test]
fn hksyn_example_decodes() {
    // [Formals H.2.2] Synchronisierung "HKSYN:8:2+1'", version 3 of
    // [Formals C.8.1.2] has the same element.
    assert_decodes(b"HKSYN:8:3+1'", &HksynV3 { mode: SyncMode::LastMessageNumber });
    assert_encodes(&HksynV3 { mode: SyncMode::NewSystemId }, 5, None, b"HKSYN:5:3+0'");
    missing::<HksynV3>(&[(b"HKSYN:8:3'", "mode")]);
    malformed::<HksynV3>(&[(b"HKSYN:8:3+3'", "mode")]);
}

#[test]
fn hisyn_examples_decode() {
    // [Formals H.2.2] Synchronisierungsantwort "HISYN:10:3:8+2'" (mode 0) and
    // "HISYN:10:3:8++3'" (mode 1), elements as in version 4 [C.8.2.2].
    let system_id =
        HisynV4 { system_id: Some(system("2")), message_number: None, signature_id: None, signature_id_ds: None };
    assert_decodes(b"HISYN:10:4:8+2'", &system_id);
    let message = HisynV4 { system_id: None, message_number: Some(num(3)), signature_id: None, signature_id_ds: None };
    assert_decodes(b"HISYN:10:4:8++3'", &message);
    let signature =
        HisynV4 { system_id: None, message_number: None, signature_id: Some(num(4711)), signature_id_ds: None };
    assert_decodes(b"HISYN:10:4:8+++4711'", &signature);
    assert_round_trip::<HisynV4>(b"HISYN:10:4:8++3'");
    assert_encodes(&system_id, 5, Some(5), b"HISYN:5:4:5+2'");
}

#[test]
fn hkend_example_decodes() {
    // [Formals H.2.2] Dialogende "HKEND:11:1+4711'".
    assert_decodes(b"HKEND:11:1+4711'", &HkendV1 { dialog_id: dialog("4711") });
    assert_encodes(&HkendV1 { dialog_id: dialog("4711") }, 11, None, b"HKEND:11:1+4711'");
    missing::<HkendV1>(&[(b"HKEND:11:1'", "dialog_id")]);
}
