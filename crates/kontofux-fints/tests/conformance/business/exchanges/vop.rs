//! Verification of Payee with PIN/TAN [VOP E.8.1]: HKVPP, the order and
//! HKTAN process 4 go out together. The flow follows the return codes, not
//! the result [VOP C.10.7, E.8.1]:
//!
//! - 0025/3091 on HKVPP: no confirmation needed, the HITAN challenge of the
//!   same answer is the order's authorisation (match).
//! - 3090 on HKVPP and 3945 on HKTAN: the result must be shown and
//!   confirmed; the HKTAN is void, and the order is sent again with HKVPA
//!   (the VoP-ID) and a new HKTAN process 4, then authorised with the TAN.
//!
//! Every response segment and code refers to the segment number of the
//! request it answers (HKVPP 3, HKTAN 5).

use kontofux_fints::dialog::{Exec, Operation, Progress};
use kontofux_fints::op::{BatchTransfer, CreditTransfer, OrderReceipt, PayloadFormat};
use kontofux_fints::sca::{Challenge, PayeeChallenge, PayeeStatus};
use kontofux_fints::types::{Amount, Currency};

use super::{Session, account, document, tan_challenge, vop_bank};
use crate::business::values::{decimal, descriptor};
use crate::dialogs::{challenge, codes};

/// The notice ("Aufklärungstext") of every deviating result.
const NOTICE: &str = "Bei Freigabe trotz Abweichung haftet die Bank nicht.";

fn payee_challenge<O: Operation>(progress: Progress<Exec<O>>) -> PayeeChallenge<O> {
    match challenge(progress) {
        Challenge::Payee(payee) => payee,
        other => panic!("expected a payee confirmation, got {other:?}"),
    }
}

#[test]
fn a_match_needs_no_confirmation_and_is_authorised_with_the_tan() {
    // [VOP E.8.1.1.1] HIVPP with RCVC, 0025 and 3091 on HKVPP, HITAN with
    // the challenge (0030 on HKTAN); HKTAN process 2 with the TAN executes.
    let mut session = vop_bank();
    let challenge = tan_challenge(session.execute(
        CreditTransfer::new(account(), document()),
        vector!("business/vop-match/02-order.request.fints"),
        vector!("business/vop-match/02-order.response.fints"),
    ));
    let check = challenge.prompt().payee().expect("the payee check is shown with the challenge").clone();
    assert_eq!(check.status(), &PayeeStatus::Match);
    assert_eq!(check.notice(), None);
    let progress = session.answer(
        challenge,
        vector!("business/vop-match/03-tan.request.fints"),
        vector!("business/vop-match/03-tan.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    assert_eq!(reply.value().payee().map(|payee| payee.status()), Some(&PayeeStatus::Match));
}

/// [VOP E.8.1.1.2] The deviating case for `op`: the confirmation, then
/// HKVPA + order + HKTAN, then the TAN. The vectors are `02-order`,
/// `03-order`, `04-tan`, each request and response.
fn confirmed<O: Operation<Output = OrderReceipt>>(op: O, vectors: [&[u8]; 6], expected: &PayeeStatus) -> OrderReceipt {
    let [first, first_answer, confirm, confirm_answer, tan, tan_answer] = vectors;
    let mut session: Session = vop_bank();
    let payee = payee_challenge(session.execute(op, first, first_answer));
    assert_eq!(payee.check().status(), expected);
    assert_eq!(payee.check().notice(), Some(NOTICE));
    let challenge = tan_challenge(session.resume(payee.confirm(), confirm, confirm_answer));
    let progress = session.answer(challenge, tan, tan_answer);
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    assert_eq!(reply.value().payee().map(|payee| payee.status()), Some(expected));
    reply.into_value()
}

#[test]
fn a_close_match_shows_the_name_on_record_and_is_confirmed() {
    // [VOP C.10.7.1.1] RVMC with the name the payee's bank has on record;
    // 3090 on HKVPP, 3945 on HKTAN.
    let expected = PayeeStatus::CloseMatch { actual_name: Some("Maximilian Mustermann".to_owned()) };
    confirmed(
        CreditTransfer::new(account(), document()),
        [
            vector!("business/vop-close-match/02-order.request.fints"),
            vector!("business/vop-close-match/02-order.response.fints"),
            vector!("business/vop-close-match/03-order.request.fints"),
            vector!("business/vop-close-match/03-order.response.fints"),
            vector!("business/vop-close-match/04-tan.request.fints"),
            vector!("business/vop-close-match/04-tan.response.fints"),
        ],
        &expected,
    );
}

#[test]
fn a_no_match_is_confirmed_like_a_close_match() {
    // [VOP C.10.7.1.1] RVNM; the codes, not the result, steer the flow.
    confirmed(
        CreditTransfer::new(account(), document()),
        [
            vector!("business/vop-no-match/02-order.request.fints"),
            vector!("business/vop-no-match/02-order.response.fints"),
            vector!("business/vop-no-match/03-order.request.fints"),
            vector!("business/vop-no-match/03-order.response.fints"),
            vector!("business/vop-no-match/04-tan.request.fints"),
            vector!("business/vop-no-match/04-tan.response.fints"),
        ],
        &PayeeStatus::NoMatch,
    );
}

#[test]
fn not_applicable_is_confirmed_like_a_close_match() {
    // [VOP C.10.7.1.1] RVNA with its reason; 3090 and 3945 as for RVMC.
    confirmed(
        CreditTransfer::new(account(), document()),
        [
            vector!("business/vop-not-applicable/02-order.request.fints"),
            vector!("business/vop-not-applicable/02-order.response.fints"),
            vector!("business/vop-not-applicable/03-order.request.fints"),
            vector!("business/vop-not-applicable/03-order.response.fints"),
            vector!("business/vop-not-applicable/04-tan.request.fints"),
            vector!("business/vop-not-applicable/04-tan.response.fints"),
        ],
        &PayeeStatus::NotApplicable { reason: Some("Keine Antwort der Empfaengerbank".to_owned()) },
    );
}

#[test]
fn a_batch_reports_its_results_as_a_payment_status_report() {
    // [VOP C.10.7.1.1] for a batch HIVPP carries the pain.002 (descriptor
    // from HKVPP's "Unterstützte Payment Status Reports") instead of a single
    // result; confirmed like a deviation.
    let total = Amount { value: decimal(1500, 0), currency: Currency::new("EUR").unwrap() };
    let mut session = vop_bank();
    let payee = payee_challenge(session.execute(
        BatchTransfer::new(account(), document()).total(total),
        vector!("business/vop-batch/02-order.request.fints"),
        vector!("business/vop-batch/02-order.response.fints"),
    ));
    let check = payee.check();
    assert_eq!(check.status(), &PayeeStatus::SeeReport);
    let report = check.report().expect("the pain.002 report");
    let pain002 = descriptor("urn:iso:std:iso:20022:tech:xsd:pain.002.001.10");
    assert_eq!(report.format(), &PayloadFormat::Sepa(pain002));
    assert!(report.bytes().windows(4).any(|status| status == b"RVMC"));
    let challenge = tan_challenge(session.resume(
        payee.confirm(),
        vector!("business/vop-batch/03-order.request.fints"),
        vector!("business/vop-batch/03-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/vop-batch/04-tan.request.fints"),
        vector!("business/vop-batch/04-tan.response.fints"),
    );
    assert_eq!(codes(session.accepted(progress).feedback()), [10, 20]);
}
