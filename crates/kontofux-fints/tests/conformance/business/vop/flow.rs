//! [VOP E.8.1] The rules of the PIN/TAN flow that show in single segments:
//! what the customer takes from one answer into the next request. The
//! whole-message exchanges are golden exchanges under
//! [`crate::business::exchanges`].
//!
//! The first message of a transfer is HKVPP 3, HKCCS 4, HKTAN 5 [VOP E.8.1
//! item 1, Abbildung 3]; after code 3945 on HKTAN the confirmation is HKVPA
//! 3, HKCCS 4 (the same order again) and a new HKTAN 5 [E.8.1 item 4, 5,
//! Abbildung 4]; with code 3091 only the challenge is answered, with HKTAN
//! process 2 [E.8.1 item 3; PINTAN B.4.3.3].

use kontofux_fints::types::Touchdown;
use kontofux_fints::v3::segment::business::vop::{HivppV1, HkvpaV1, HkvppV1};
use kontofux_fints::v3::segment::pintan::{HktanV7, TanProcess};

use super::{hkvpp, id};
use crate::support::segments::{assert_encodes, decode, sid};

#[test]
fn hkvpa_returns_the_vop_id_of_hivpp_unchanged() {
    // [VOP C.10.7.1.2] VOP-ID: "Es ist der entsprechende Wert aus HIVPP
    // einzustellen."
    let answer = b"HIVPP:5:1:3+@8@VOPID003+20261204:130000++++DE02120300000000202051::::RVNM'";
    let vop_id = decode::<HivppV1>(answer).unwrap().segment.vop_id.unwrap();
    assert_encodes(&HkvpaV1 { vop_id }, 3, None, b"HKVPA:3:1+@8@VOPID003'");
}

#[test]
fn the_filler_notprovided_is_returned_like_an_id() {
    // [VOP C.10.7] in the migration phase a bank may send the filler
    // "notprovided" as VoP-ID and receive it back; [C.10.7.1.1] allowed after
    // it too; [E.8.3.3] or another filler.
    let vop_id = decode::<HivppV1>(b"HIVPP:5:1:3+@11@notprovided'").unwrap().segment.vop_id.unwrap();
    assert_eq!(vop_id, id("notprovided"));
    assert_encodes(&HkvpaV1 { vop_id }, 3, None, b"HKVPA:3:1+@11@notprovided'");
}

#[test]
fn polling_sends_hkvpp_alone_with_polling_id_and_touchdown() {
    // [VOP C.10.7.1.1] Belegungsrichtlinien: "Dazu wird der HKVPP alleine
    // solange erneut eingereicht, bis eine abschließende Antwort (HIVPP mit
    // VOP-ID) vorliegt."; Polling-ID M with the touchdown point of code 3040
    // [Codes B.3, Formals B.6.3]; [VOP E.8.1 Abbildung 4] 3040 with HIVPP.
    let answer = b"HIVPP:5:1:3+++@8@POLL0001+++DE02120300000000202051::::PDNG++2'";
    let pending = decode::<HivppV1>(answer).unwrap().segment;
    assert_eq!(pending.vop_id, None);
    let again =
        HkvppV1 { polling_id: pending.polling_id, touchdown: Some(Touchdown::new("TD0001").unwrap()), ..hkvpp() };
    assert_encodes(
        &again,
        3,
        None,
        b"HKVPP:3:1+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10+@8@POLL0001++TD0001'",
    );
}

#[test]
fn the_tan_is_for_the_payment_order_not_for_hkvpp() {
    // [VOP C.10.7.1.1] "Der HKVPP ist nicht TAN-pflichtig."; [E.8.1] item 1:
    // HKVPP, HKTAN and the order go together; item 4: after a deviation
    // HKVPA, HKTAN and the order. HKTAN process 4 names the order segment in
    // both messages [PINTAN B.5.2 a)].
    let hktan = HktanV7 {
        process: TanProcess::Four,
        segment: Some(sid("HKCCS")),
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
    assert_encodes(&hktan, 5, None, b"HKTAN:5:7+4+HKCCS'");
}
