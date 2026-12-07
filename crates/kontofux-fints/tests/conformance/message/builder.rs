//! Writing messages: [Formals B.5.2, B.5.3, B.6.1, B.8, C.4.2, C.5].

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::{Language, ProductId};
use kontofux_fints::v3::message::MessageBuilder;
use kontofux_fints::v3::segment::admin::{
    FeedbackEntry, HirmgV2, HkendV1, HkidnV2, HksynV3, HkvvbV3, SyncMode, SystemStatus,
};
use kontofux_fints::v3::segment::pintan::{HktanV6, TanProcess};

use super::{bank_header, customer_header};
use crate::support::envelope::{hnsha, hnshk, hnvsk};
use crate::support::fixture::{BANK_CODE, USER};
use crate::support::segments::{an, customer, dialog, kik, num, sid, system};
use crate::support::wire::{assert_wire_eq, parse_clean};

fn hkidn(customer_id: &str, system_id: &str, status: SystemStatus) -> HkidnV2 {
    HkidnV2 {
        bank: kik(BANK_CODE),
        customer: customer(customer_id),
        system_id: system(system_id),
        system_status: status,
    }
}

fn hkvvb(bpd: u64, language: Language) -> HkvvbV3 {
    HkvvbV3 {
        bpd_version: num(bpd),
        upd_version: num(0),
        language,
        product: ProductId::new("EXAMPLEPRODUCT").unwrap(),
        product_version: an("1.0"),
    }
}

fn anonymous_init() -> Vec<u8> {
    let mut builder = MessageBuilder::new(customer_header("0", 1));
    builder.push(&hkidn("9999999999", "0", SystemStatus::NotRequired), None).unwrap();
    builder.push(&hkvvb(0, Language::BankDefault), None).unwrap();
    let hktan = HktanV6 {
        process: TanProcess::Four,
        segment: Some(sid("HKIDN")),
        account: None,
        order_hash: None,
        order_reference: None,
        more_tans: None,
        cancel: None,
        sms_account: None,
        challenge_class: None,
        challenge_parameters: None,
        medium: None,
        hhd_uc: None,
    };
    builder.push(&hktan, None).unwrap();
    builder.finish().unwrap()
}

#[test]
fn an_anonymous_initialisation_is_head_segments_and_tail() {
    // [Formals C.5.1] HNHBK, HKIDN, HKVVB, HNHBS without signature;
    // [PINTAN B.4.3.1] with HKTAN #6 to signal SCA ability.
    assert_wire_eq(&anonymous_init(), vector!("dialogs/anonymous/01-init.request.fints"));
}

#[test]
fn the_size_in_the_head_is_the_size_of_the_message() {
    // [Formals B.5.2] Nachrichtengröße; [G] twelve digits with leading zeros.
    let message = anonymous_init();
    let head = format!("HNHBK:1:3+{:012}+", message.len());
    assert!(message.starts_with(head.as_bytes()), "{}", String::from_utf8_lossy(&message));
}

#[test]
fn segments_are_numbered_from_one_and_the_tail_repeats_the_message_number() {
    // [Formals B.5.1] Segmentnummer >= 1, [B.5.3] "Es ist die Nummer der
    // Nachricht einzustellen, die auch im Nachrichtenkopf eingestellt ist."
    let mut builder = MessageBuilder::new(customer_header("DIALOG0001", 7));
    let first = builder.push(&HkendV1 { dialog_id: dialog("DIALOG0001") }, None).unwrap();
    let second = builder.push(&HkendV1 { dialog_id: dialog("DIALOG0001") }, None).unwrap();
    assert_eq!((first, second), (2, 3));
    let message = builder.finish().unwrap();
    let parsed = parse_clean(&message);
    let numbers: Vec<_> = parsed.segments().map(|segment| segment.head().number).collect();
    assert_eq!(numbers, [1, 2, 3, 4]);
    assert!(message.ends_with(b"HNHBS:4:1+7'"));
}

#[test]
fn a_dialog_end_names_the_dialog() {
    // [Formals C.5.3] anonymous dialog end: HNHBK, HKEND, HNHBS.
    let mut builder = MessageBuilder::new(customer_header("ANON0001", 2));
    builder.push(&HkendV1 { dialog_id: dialog("ANON0001") }, None).unwrap();
    assert_wire_eq(&builder.finish().unwrap(), vector!("dialogs/anonymous/02-end.request.fints"));
}

#[test]
fn a_bank_message_refers_to_the_customer_message() {
    // [Formals B.5.2] Bezugsnachricht M in bank messages; [C.4.3] 0100.
    let mut builder = MessageBuilder::new(bank_header("ANON0001", 2));
    let feedback = FeedbackEntry {
        code: ReturnCode::DIALOG_ENDED,
        element: None,
        text: Some(an("Dialog beendet.")),
        parameters: vec![],
    };
    builder.push(&HirmgV2 { feedback: vec![feedback] }, None).unwrap();
    assert_wire_eq(&builder.finish().unwrap(), vector!("dialogs/anonymous/02-end.response.fints"));
}

#[test]
fn an_encrypted_message_keeps_the_numbers_inside_the_envelope() {
    // [Formals B.8] HNVSK 998 and HNVSD 999 hold segments 2 to n-1; the tail
    // keeps number n. [Formals C.8.1.1] the synchronisation message.
    let mut builder = MessageBuilder::encrypted(customer_header("0", 1), hnvsk(1, "0"));
    let numbers = [
        builder.push(&hnshk(1, 999, "66052", "0"), None).unwrap(),
        builder.push(&hkidn(USER, "0", SystemStatus::Required), None).unwrap(),
        builder.push(&hkvvb(12, Language::German), None).unwrap(),
        builder.push(&HksynV3 { mode: SyncMode::NewSystemId }, None).unwrap(),
        builder.push(&hnsha("66052", None), None).unwrap(),
    ];
    assert_eq!(numbers, [2, 3, 4, 5, 6]);
    assert_wire_eq(&builder.finish().unwrap(), vector!("dialogs/sync/01-sync.request.fints"));
}
