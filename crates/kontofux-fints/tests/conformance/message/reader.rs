//! Reading messages: [Formals B.5, B.7.1, B.7.5.2, B.7.6, B.8].

use kontofux_fints::compat::{Conformance, DeviationKind, Deviations};
use kontofux_fints::feedback::{Feedback, Scope};
use kontofux_fints::limits::Limits;
use kontofux_fints::security::PinTan;
use kontofux_fints::v3::message::{self, Frame, Incoming, MessageError};
use kontofux_fints::v3::segment::DecodeCx;
use kontofux_fints::v3::segment::admin::HnhbkV3;

use crate::support::segments::{dialog, num};
use crate::support::spec::spec_vector;
use crate::support::wire::{read_message, show};

/// What a message shows once read, its PIN/TAN envelope opened.
#[derive(Debug)]
struct Read {
    header: HnhbkV3,
    encrypted: bool,
    ids: Vec<String>,
    feedback: Vec<(u16, Scope)>,
}

impl Read {
    fn of(frame: &Frame<'_>, incoming: &Incoming<'_>) -> Self {
        let mut deviations = Deviations::new();
        let set = incoming.feedback(&mut DecodeCx::new(Conformance::Strict, &mut deviations)).unwrap();
        Self {
            header: frame.header().clone(),
            encrypted: frame.is_encrypted(),
            ids: incoming.segments().map(|segment| segment.head().id.as_str().to_owned()).collect(),
            feedback: set.iter().map(|feedback: &Feedback| (feedback.code().get(), feedback.scope())).collect(),
        }
    }
}

fn read(input: &[u8]) -> (Result<Read, MessageError>, Vec<DeviationKind>) {
    let mut deviations = Deviations::new();
    let result = read_message(input, &Limits::default(), Conformance::Tolerant, &mut deviations, Read::of);
    (result, deviations.into_vec().into_iter().map(|deviation| deviation.kind()).collect())
}

fn read_clean(input: &[u8]) -> Read {
    let (result, deviations) = read(input);
    let read = result.unwrap_or_else(|error| panic!("{error:?}: {}", show(input)));
    assert!(deviations.is_empty(), "{deviations:?}");
    read
}

const ANSWERS: &[&[u8]] = &[
    vector!("dialogs/anonymous/01-init.response.fints"),
    vector!("dialogs/sync/01-sync.response.fints"),
    vector!("dialogs/login_tan/02-tan.response.fints"),
    vector!("dialogs/login_exempt/01-init.response.fints"),
    vector!("dialogs/decoupled/02-poll.response.fints"),
    ENCRYPTED,
];

/// An encrypted bank answer with HIRMG and HIRMS (synthetic).
const ENCRYPTED: &[u8] = vector!("dialogs/login_rejected/01-init.response.fints");

/// An abort message as [Formals B.7.6] defines it (synthetic).
const ABORT: &[u8] = vector!("messages/abort.response.fints");

#[test]
fn an_encrypted_bank_message_is_read_with_its_envelope_dissolved() {
    // [Formals B.8] HNHBK, HNVSK, HNVSD(HIRMG, HIRMS), HNHBS.
    let incoming = read_clean(ENCRYPTED);
    assert!(incoming.encrypted);
    assert_eq!(incoming.ids, ["HIRMG", "HIRMS"]);
    let header = &incoming.header;
    assert_eq!((header.dialog_id.clone(), header.number), (dialog("DIALOG0005"), num(1)));
    let reference = header.reference.as_ref().unwrap();
    assert_eq!((reference.dialog_id.clone(), reference.number), (dialog("DIALOG0005"), num(1)));
}

#[test]
fn the_specifications_encrypted_dialog_end_is_read_with_its_envelope_dissolved() {
    // [PINTAN F.2.5 b)] HNHBK, HNVSK, HNVSD(HIRMG, HIRMS), HNHBS; [Formals B.8].
    let Some(input) = spec_vector("pintan/F.2.5-dialog-end.response.fints") else { return };
    let incoming = read_clean(&input);
    assert!(incoming.encrypted);
    assert_eq!(incoming.ids, ["HIRMG", "HIRMS"]);
    let header = &incoming.header;
    assert_eq!((header.dialog_id.clone(), header.number), (dialog("4711"), num(4)));
    let reference = header.reference.as_ref().unwrap();
    assert_eq!((reference.dialog_id.clone(), reference.number), (dialog("4711"), num(4)));
}

#[test]
fn return_codes_keep_their_scope_and_wire_order() {
    // [Formals B.7.2] HIRMG: the whole message; [B.7.3] HIRMS: the customer
    // segment in its head's reference.
    let incoming = read_clean(ENCRYPTED);
    assert_eq!(
        incoming.feedback,
        [(9050, Scope::Message), (9800, Scope::Message), (9942, Scope::Segment { number: 6 })]
    );
    let incoming = read_clean(vector!("dialogs/anonymous/01-init.response.fints"));
    let expected = [
        (10, Scope::Message),
        (3050, Scope::Segment { number: 3 }),
        (20, Scope::Segment { number: 3 }),
        (3076, Scope::Segment { number: 4 }),
    ];
    assert_eq!(incoming.feedback, expected);
}

#[test]
fn the_return_codes_of_the_specifications_dialog_end_keep_their_scope() {
    // [PINTAN F.2.5 b)] HIRMG for the message, HIRMS for segment 3.
    let Some(input) = spec_vector("pintan/F.2.5-dialog-end.response.fints") else { return };
    let incoming = read_clean(&input);
    assert_eq!(incoming.feedback, [(100, Scope::Message), (20, Scope::Segment { number: 3 })]);
}

#[test]
fn a_customer_message_carries_no_reference() {
    // [PINTAN B.8.2] a signed dialog initialisation of the golden exchanges;
    // [Formals B.5.2] Bezugsnachricht N in customer messages.
    let incoming = read_clean(vector!("dialogs/sync/01-sync.request.fints"));
    assert!(incoming.header.reference.is_none());
    assert_eq!(incoming.header.dialog_id, dialog("0"));
    assert_eq!(incoming.ids, ["HNSHK", "HKIDN", "HKVVB", "HKSYN", "HNSHA"]);
}

#[test]
fn the_specifications_dialog_initialisation_carries_no_reference() {
    // [PINTAN F.2.2 a)] the one-step dialog initialisation; [Formals B.5.2]
    // Bezugsnachricht N in customer messages.
    let Some(input) = spec_vector("pintan/F.2.2-dialog-init.request.fints") else { return };
    let incoming = read_clean(&input);
    assert!(incoming.header.reference.is_none());
    assert_eq!(incoming.header.dialog_id, dialog("0"));
    assert_eq!(incoming.ids, ["HNSHK", "HKIDN", "HKVVB", "HNSHA"]);
}

#[test]
fn every_bank_answer_of_the_vectors_refers_to_its_request() {
    // [Formals B.5.2] Bezugsnachricht: dialog id assigned by the bank and the
    // number of the customer message [G "Bezugsnachricht"].
    let example = spec_vector("pintan/F.2.5-dialog-end.response.fints");
    for answer in ANSWERS.iter().copied().chain(example.as_deref()) {
        let incoming = read_clean(answer);
        let header = &incoming.header;
        let reference = header.reference.as_ref().expect("bank messages carry a reference");
        assert_eq!(reference.dialog_id, header.dialog_id, "{}", show(answer));
        assert_eq!(reference.number, header.number, "{}", show(answer));
    }
}

#[test]
fn the_abort_message_is_read() {
    // [Formals B.7.6] HNHBK, HIRMG, HNHBS, neither signed nor encrypted;
    // dialog id "unbekannt" when the error hit the initialisation.
    let incoming = read_clean(ABORT);
    assert!(!incoming.encrypted);
    assert_eq!(incoming.header.dialog_id, dialog("unbekannt"));
    assert_eq!(incoming.feedback, [(9800, Scope::Message), (9050, Scope::Message)]);
}

#[test]
fn the_specifications_abort_message_is_read() {
    // [Formals B.7.6] the example with codes 9800 and 9185.
    let Some(input) = spec_vector("formals/B.7.6-abort.response.fints") else { return };
    let incoming = read_clean(&input);
    assert!(!incoming.encrypted);
    assert_eq!(incoming.header.dialog_id, dialog("unbekannt"));
    assert_eq!(incoming.feedback, [(9800, Scope::Message), (9185, Scope::Message)]);
}

#[test]
fn a_wrong_size_in_the_head_is_tolerated_and_reported() {
    // [Formals B.7.6] "Nachrichtenlänge ungleich" is an abort reason for a
    // bank; a client accepts it as a deviation [ARCHITECTURE §14.1].
    let mut input = ENCRYPTED.to_vec();
    input[10..22].copy_from_slice(b"000000000999");
    let (result, deviations) = read(&input);
    assert!(result.is_ok());
    assert_eq!(deviations, [DeviationKind::MessageSizeMismatch]);
}

#[test]
fn a_gap_in_the_segment_numbers_is_tolerated_and_reported() {
    // [Formals B.5.1] segments are numbered consecutively [B.8].
    let input = b"HNHBK:1:3+000000000093+300+D1+1+D1:1'HIRMG:3:2+0010::Nachricht entgegengenommen.'HNHBS:4:1+1'";
    let (result, deviations) = read(input);
    assert!(result.is_ok());
    assert_eq!(deviations, [DeviationKind::SegmentNumberGap]);
}

#[test]
fn a_message_must_start_with_its_head() {
    // [Formals B.7.5.2] "Die Nachricht muss mit der Zeichenkette „HNHBK:1:“
    // beginnen."
    let (result, _) = read(b"HIRMG:1:2+0010::x'HNHBS:2:1+1'");
    assert!(matches!(result, Err(MessageError::NoHead)), "{result:?}");
    let (result, _) = read(b"HNHBK:2:3+000000000049+300+D1+1+D1:1'HNHBS:3:1+1'");
    assert!(matches!(result, Err(MessageError::NoHead)), "{result:?}");
}

#[test]
fn a_message_must_end_with_its_tail() {
    // [Formals B.5.3] HNHBS ends every message.
    let (result, _) = read(b"HNHBK:1:3+000000000055+300+D1+1+D1:1'HIRMG:2:2+0010::x'");
    assert!(matches!(result, Err(MessageError::NoTail)), "{result:?}");
}

#[test]
fn head_and_tail_must_agree_on_the_message_number() {
    // [Formals B.5.3] the tail repeats the number of the head.
    let (result, _) = read(b"HNHBK:1:3+000000000067+300+D1+1+D1:1'HIRMG:2:2+0010::x'HNHBS:3:1+2'");
    assert!(matches!(result, Err(MessageError::NumberMismatch { head: 1, tail: 2 })), "{result:?}");
}

#[test]
fn an_encryption_head_needs_the_encrypted_data() {
    // [Formals B.8] HNVSK and HNVSD come as a pair.
    let mut input = ENCRYPTED.to_vec();
    let start = input.windows(9).position(|window| window == b"HNVSD:999").unwrap();
    let tail = input.windows(5).position(|window| window == b"HNHBS").unwrap();
    input.drain(start..tail);
    let (result, _) = read(&input);
    assert!(matches!(result, Err(MessageError::BrokenEnvelope)), "{result:?}");
}

#[test]
fn the_reader_leaves_the_envelope_to_the_security_mechanism() {
    // [Formals B.8] what HNVSD holds is the security mechanism's business
    // [ARCHITECTURE §6]: the reader takes the frame apart and reads segments
    // only from content the mechanism opened.
    let input = ENCRYPTED;
    let (limits, strict) = (Limits::default(), Conformance::Strict);
    let mut deviations = Deviations::new();
    let frame = message::read_with(input, &limits, strict, &mut deviations).unwrap();
    assert!(frame.is_encrypted());
    let unopened = frame.contents(None, &limits, strict, &mut deviations);
    assert!(matches!(unopened, Err(MessageError::BrokenEnvelope)), "{unopened:?}");

    let opened = PinTan::open_envelope(&frame).unwrap();
    let incoming = frame.contents(Some(opened.as_bytes()), &limits, strict, &mut deviations).unwrap();
    let ids: Vec<_> = incoming.segments().map(|segment| segment.head().id.as_str().to_owned()).collect();
    assert_eq!(ids, ["HIRMG", "HIRMS"]);
}

#[test]
fn a_message_without_envelope_takes_no_opened_content() {
    // [Formals B.7.6] the abort message is neither encrypted nor signed.
    let input = ABORT;
    let (limits, strict) = (Limits::default(), Conformance::Strict);
    let mut deviations = Deviations::new();
    let frame = message::read_with(input, &limits, strict, &mut deviations).unwrap();
    let foreign = frame.contents(Some(b"HIRMG:2:2+0010::x'"), &limits, strict, &mut deviations);
    assert!(matches!(foreign, Err(MessageError::BrokenEnvelope)), "{foreign:?}");
    assert_eq!(frame.contents(None, &limits, strict, &mut deviations).unwrap().segments().count(), 1);
}
