//! [PINTAN B.5.1] HKTAN and HITAN version 6, [B.5.2] version 7.

use kontofux_fints::types::{Date, Time};
use kontofux_fints::v3::segment::pintan::{ChallengeValidity, HitanV6, HitanV7, HktanV6, HktanV7, TanProcess};
use kontofux_fints::v3::segment::pintan::{Hitan, Hitans, Hktan};
use kontofux_fints::v3::segment::{EncodeError, Family, Segment};

use super::{malformed, missing, too_long};
use crate::support::segments::{
    an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, sid, token,
};

fn hktan7(process: TanProcess) -> HktanV7 {
    HktanV7 {
        process,
        segment: None,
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
    }
}

fn hktan6(process: TanProcess) -> HktanV6 {
    let v7 = hktan7(process);
    HktanV6 {
        process: v7.process,
        segment: v7.segment,
        account: v7.account,
        order_hash: v7.order_hash,
        order_reference: v7.order_reference,
        more_tans: v7.more_tans,
        cancel: v7.cancel,
        sms_account: v7.sms_account,
        challenge_class: v7.challenge_class,
        challenge_parameters: v7.challenge_parameters,
        medium: v7.medium,
        hhd_uc: v7.hhd_uc,
    }
}

#[test]
fn hktan_example_of_a_dialog_initialisation() {
    // [Formals H.2.4.1] "HKTAN:5:6+4+HKIDN+++1234567890ABCDEF'":
    // process 4, segment HKIDN, an order reference.
    let expected = HktanV6 {
        segment: Some(sid("HKIDN")),
        order_reference: Some(token("1234567890ABCDEF")),
        ..hktan6(TanProcess::Four)
    };
    assert_decodes(b"HKTAN:5:6+4+HKIDN+++1234567890ABCDEF'", &expected);
    assert_round_trip::<HktanV6>(b"HKTAN:5:6+4+HKIDN+++1234567890ABCDEF'");
}

#[test]
fn hktan_process_4_of_the_login() {
    // [PINTAN B.4.3.3] Schritt 1a: HKTAN process 4 with Segmentkennung HKIDN.
    let login = HktanV7 { segment: Some(sid("HKIDN")), ..hktan7(TanProcess::Four) };
    assert_encodes(&login, 5, None, b"HKTAN:5:7+4+HKIDN'");
}

#[test]
fn hktan_process_2_sends_the_reference() {
    // [PINTAN B.4.3.3] Schritt 2a: process 2, order reference, Weitere TAN
    // folgt N.
    let tan =
        HktanV7 { order_reference: Some(token("ORDERREF0001")), more_tans: Some(false), ..hktan7(TanProcess::Two) };
    assert_encodes(&tan, 3, None, b"HKTAN:3:7+2++++ORDERREF0001+N'");
    assert_round_trip::<HktanV7>(b"HKTAN:3:7+2++++ORDERREF0001+N'");
}

#[test]
fn hktan_process_s_polls_a_decoupled_approval() {
    // [PINTAN B.4.3.4] Schritt 2a: process S, the order reference, Weitere
    // TAN folgt N.
    let poll =
        HktanV7 { order_reference: Some(token("ORDERREF0002")), more_tans: Some(false), ..hktan7(TanProcess::Status) };
    assert_encodes(&poll, 3, None, b"HKTAN:3:7+S++++ORDERREF0002+N'");
}

#[test]
fn hktan_conditional_elements_when_writing() {
    // [PINTAN B.5.2 a)] Segmentkennung M for process 1; Auftragsreferenz M for
    // 2, 3, S; Weitere TAN folgt M for 1, 2, S and N for 3, 4; Auftrag
    // stornieren only with process 2; Challenge-Klasse N unless process 1.
    let reference = || Some(token("REF"));
    let cases: Vec<(HktanV7, EncodeError)> = vec![
        (HktanV7 { more_tans: Some(false), ..hktan7(TanProcess::One) }, EncodeError::Missing { field: "segment" }),
        (
            HktanV7 { more_tans: Some(false), ..hktan7(TanProcess::Two) },
            EncodeError::Missing { field: "order_reference" },
        ),
        (
            HktanV7 { more_tans: Some(false), ..hktan7(TanProcess::Status) },
            EncodeError::Missing { field: "order_reference" },
        ),
        (
            HktanV7 { order_reference: reference(), ..hktan7(TanProcess::Two) },
            EncodeError::Missing { field: "more_tans" },
        ),
        (
            HktanV7 { order_reference: reference(), ..hktan7(TanProcess::Status) },
            EncodeError::Missing { field: "more_tans" },
        ),
        (
            HktanV7 { segment: Some(sid("HKIDN")), more_tans: Some(false), ..hktan7(TanProcess::Four) },
            EncodeError::NotAllowed { field: "more_tans" },
        ),
        (
            HktanV7 { order_reference: reference(), more_tans: Some(false), ..hktan7(TanProcess::Three) },
            EncodeError::NotAllowed { field: "more_tans" },
        ),
        (
            HktanV7 { segment: Some(sid("HKIDN")), cancel: Some(true), ..hktan7(TanProcess::Four) },
            EncodeError::NotAllowed { field: "cancel" },
        ),
        (
            HktanV7 {
                segment: Some(sid("HKIDN")),
                challenge_class: Some(crate::support::segments::num(99)),
                ..hktan7(TanProcess::Four)
            },
            EncodeError::NotAllowed { field: "challenge_class" },
        ),
    ];
    for (segment, error) in &cases {
        assert_encode_fails(segment, error.clone());
    }
}

#[test]
fn hktan_version_6_has_no_process_s() {
    // [PINTAN B.5.1 a)] TAN-Prozess 1, 2, 3, 4; "S" arrives with version 7.
    malformed::<HktanV6>(&[(b"HKTAN:3:6+S++++REF+N'", "process")]);
    let poll = HktanV6 { order_reference: Some(token("REF")), more_tans: Some(false), ..hktan6(TanProcess::Status) };
    assert_encode_fails(&poll, EncodeError::Invalid { field: "process" });
}

#[test]
fn hktan_table() {
    // [PINTAN B.5.2 a)] TAN-Prozess M; Segmentkennung an ..6; Auftragsreferenz
    // an ..35; Weitere TAN folgt jn.
    missing::<HktanV7>(&[(b"HKTAN:5:7++HKIDN'", "process")]);
    malformed::<HktanV7>(&[
        (b"HKTAN:5:7+5+HKIDN'", "process"),
        (b"HKTAN:3:7+2++++REF+X'", "more_tans"),
        (b"HKTAN:5:7+4+HKIDNXX'", "segment"),
    ]);
    too_long::<HktanV7>(b"HKTAN:3:7+2++++123456789012345678901234567890123456+N'");
}

#[test]
fn hitan_challenge_of_process_4() {
    // [PINTAN B.4.3.3] Schritt 1b: HITAN process 4 with order reference and
    // challenge; [B.5.2 b)] Gültigkeitsdatum und -uhrzeit.
    let bytes = b"HITAN:4:7:5+4++ORDERREF0001+Bitte geben Sie die TAN ein.++20261204:121500'";
    let expected = HitanV7 {
        process: TanProcess::Four,
        order_hash: None,
        order_reference: Some(token("ORDERREF0001")),
        challenge: Some(an("Bitte geben Sie die TAN ein.")),
        challenge_hhd_uc: None,
        valid_until: Some(ChallengeValidity {
            date: Date::new(2026, 12, 4).unwrap(),
            time: Time::new(12, 15, 0).unwrap(),
        }),
        medium: None,
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HitanV7>(bytes);
}

#[test]
fn hitan_without_strong_authentication_carries_fillers() {
    // [PINTAN B.4.3.3] Schritt 2b (A): "noref" and "nochallenge".
    let expected = HitanV7 {
        process: TanProcess::Four,
        order_hash: None,
        order_reference: Some(token("noref")),
        challenge: Some(an("nochallenge")),
        challenge_hhd_uc: None,
        valid_until: None,
        medium: None,
    };
    assert_decodes(b"HITAN:6:7:5+4++noref+nochallenge'", &expected);
}

#[test]
fn hitan_version_6_and_its_table() {
    // [PINTAN B.5.1 b)] the same elements without process S; HHD_UC binary.
    let bytes = b"HITAN:4:6:5+4++REF+Challenge+@3@\x01\x02\x03'";
    assert_round_trip::<HitanV6>(bytes);
    missing::<HitanV6>(&[(b"HITAN:4:6:5'", "process")]);
    malformed::<HitanV6>(&[(b"HITAN:4:6:5+S++REF'", "process")]);
    malformed::<HitanV7>(&[(b"HITAN:4:7:5+4++REF+x++20261232:121500'", "valid_until")]);
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [ARCHITECTURE §5.1] one variant per implemented version.
    assert_eq!((Hktan::ID, Hktan::IMPLEMENTED), (HktanV7::ID, [6, 7].as_slice()));
    assert_eq!((Hitan::ID, Hitan::IMPLEMENTED), (HitanV7::ID, [6, 7].as_slice()));
    assert_eq!(Hitans::IMPLEMENTED, [6, 7]);
}
