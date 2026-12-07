//! Payments with two-step TAN, process variant 2 [PINTAN B.4.2.1.1]: the
//! order goes out with HKTAN process 4 (Segmentkennung = the order), the
//! bank answers 0030 with the challenge in HITAN; HKTAN process 2 carries
//! the order reference and "Weitere TAN folgt" N, the TAN in the signature
//! tail [PINTAN B.9.7], and the answer brings the order's return codes and
//! response segments (Schritt 2b), which refer to that HKTAN.

use kontofux_fints::dialog::{Exec, Operation, Progress};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{BatchTransfer, CreditTransfer, OrderReceipt, ScheduledTransfer};
use kontofux_fints::types::OrderId;
use kontofux_fints::types::{Amount, Currency};

use super::{Session, account, document, plain_bank, tan_challenge};
use crate::business::values::decimal;
use crate::dialogs::codes;

/// Steps 1 and 2 of [PINTAN B.4.2.1.1] for `op`, against the vectors
/// `NN-order` and `NN-tan` given in that order. The order reference of the
/// challenge comes back in HKTAN process 2, which the vector checks.
fn with_tan<O: Operation<Output = OrderReceipt>>(
    session: &mut Session,
    op: O,
    vectors: [&[u8]; 4],
) -> Reply<OrderReceipt> {
    let [order, order_answer, tan, tan_answer] = vectors;
    let challenge = tan_challenge::<O>(session.execute(op, order, order_answer));
    assert_eq!(challenge.prompt().text(), "Bitte geben Sie die TAN ein.");
    let progress: Progress<Exec<O>> = session.answer(challenge, tan, tan_answer);
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    reply
}

#[test]
fn hkccs_is_authorised_with_a_tan() {
    // [Messages C.10.2.1] HKCCS: `kti` of the debtor, SEPA descriptor from
    // HISPAS, the pain.001 as `bin`; no response segment.
    let mut session = plain_bank();
    let reply = with_tan(
        &mut session,
        CreditTransfer::new(account(), document()),
        [
            vector!("business/transfer/02-order.request.fints"),
            vector!("business/transfer/02-order.response.fints"),
            vector!("business/transfer/03-tan.request.fints"),
            vector!("business/transfer/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id(), None);
    assert_eq!(reply.value().payee(), None);
}

#[test]
fn hkipz_sends_an_instant_payment() {
    // [Messages C.10.2.9.1] HKIPZ version 2 (the highest HIIPZS offers).
    // HIIPZS says "Umwandlung nach SEPA-Überweisung zulässig erlaubt" = J,
    // which makes "Umwandlung nach SEPA-Überweisung zulässig" mandatory
    // [Messages C.10.2.9.1.2, element 5 "M: ... (BPD) = J"]: the operation
    // does not ask for a conversion, so it sends N. HIIPZ returns the order
    // id.
    let mut session = plain_bank();
    let reply = with_tan(
        &mut session,
        CreditTransfer::new(account(), document()).instant(),
        [
            vector!("business/instant/02-order.request.fints"),
            vector!("business/instant/02-order.response.fints"),
            vector!("business/instant/03-tan.request.fints"),
            vector!("business/instant/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("INSTANT-0001"));
}

#[test]
fn hkcse_returns_the_order_id_of_the_scheduled_transfer() {
    // [Messages C.10.2.2.1] HKCSE: the execution date is in the pain.001;
    // HICSE: "Auftragsidentifikation", needed to change or delete it.
    let mut session = plain_bank();
    let reply = with_tan(
        &mut session,
        ScheduledTransfer::new(account(), document()),
        [
            vector!("business/scheduled/02-order.request.fints"),
            vector!("business/scheduled/02-order.response.fints"),
            vector!("business/scheduled/03-tan.request.fints"),
            vector!("business/scheduled/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("SCHED-2026-0001"));
}

#[test]
fn hkccm_states_the_control_sum_the_bank_requires() {
    // [Messages C.10.3.1.1] HKCCM: `kti`, Summenfeld (HICCMS "Summenfeld
    // benötigt" J), "Einzelbuchung gewünscht" left out (not wanted),
    // descriptor and pain.001; no response segment.
    let total = Amount { value: decimal(1500, 0), currency: Currency::new("EUR").unwrap() };
    let mut session = plain_bank();
    let reply = with_tan(
        &mut session,
        BatchTransfer::new(account(), document()).total(total),
        [
            vector!("business/batch/02-order.request.fints"),
            vector!("business/batch/02-order.response.fints"),
            vector!("business/batch/03-tan.request.fints"),
            vector!("business/batch/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id(), None);
}
