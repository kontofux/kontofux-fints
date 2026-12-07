//! SEPA direct debits [Messages C.10.2.5, C.10.2.6, C.10.3.2]: a single CORE
//! debit, a B2B debit and a batch, each authorised with a TAN; the list of
//! the pending debits without one; the cancellation of a listed debit with a
//! TAN. The bank is the one of BPD 22 (`business/debit-bank/`), which adds
//! the direct debit parameters and permits the transactions in the UPD.

use kontofux_fints::dialog::{Authenticated, Dialog, Exec, Operation, Progress};
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{
    BatchDirectDebit, CancelDirectDebit, Cancellation, DebitScheme, DirectDebit, OrderReceipt, PaymentStatus,
    ScheduledDebits, SepaDocument,
};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::OrderId;
use kontofux_fints::types::{Amount, Currency, TanMethodId};

use super::{Session, account, fetch_bpd, synchronize, tan_challenge};
use crate::business::debit::pain_008;
use crate::business::values::decimal;
use crate::dialogs::{built, codes, done, exchange};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};

/// The pain.008 document of the exchanges (96 bytes, synthetic).
const DOCUMENT: &[u8] =
    b"<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.008.001.08\"><CstmrDrctDbtInitn/></Document>";

fn document() -> SepaDocument {
    SepaDocument::new(pain_008(), DOCUMENT.to_vec())
}

/// Logged in at the bank of BPD 22, whose UPD permit the direct debits.
fn debit_bank() -> Session {
    let mut state = AccessState::new();
    fetch_bpd(&mut state, vector!("business/debit-bank/01-bpd.response.fints"));
    synchronize(&mut state, vector!("business/debit-bank/02-sync.request.fints"));
    state.select_tan_method(TanMethodId::new(912).unwrap()).unwrap();
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), &state, &credentials(), &mut env(&mut entropy)));
    let opened = done(exchange(
        transmit,
        vector!("business/debit-bank/03-login.request.fints"),
        vector!("business/debit-bank/03-login.response.fints"),
        &mut state,
        &mut entropy,
    ));
    Session { state, dialog: Some(opened.dialog), entropy }
}

/// The order and TAN steps of [PINTAN B.4.2.1.1] against `NN-order` and
/// `NN-tan` of `directory`.
fn with_tan<O: Operation<Output = OrderReceipt>>(
    session: &mut Session,
    op: O,
    vectors: [&[u8]; 4],
) -> Reply<OrderReceipt> {
    let [order, order_answer, tan, tan_answer] = vectors;
    let challenge = tan_challenge::<O>(session.execute(op, order, order_answer));
    let progress: Progress<Exec<O>> = session.answer(challenge, tan, tan_answer);
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    reply
}

#[test]
fn hkdse_submits_a_core_debit_authorised_with_a_tan() {
    // [Messages C.10.2.5.4.2] HKDSE version 2 (the highest HIDSES offers):
    // `kti` of the creditor, the pain.008 schema of HISPAS, the document;
    // HIDSE returns the order id. No HKVPP: the bank has no HIVPPS that
    // lists HKDSE as "VOP-pflichtiger Zahlungsverkehrsauftrag" [VOP D].
    let mut session = debit_bank();
    let reply = with_tan(
        &mut session,
        DirectDebit::new(account(), document()),
        [
            vector!("business/debit/02-order.request.fints"),
            vector!("business/debit/02-order.response.fints"),
            vector!("business/debit/03-tan.request.fints"),
            vector!("business/debit/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("DEBIT-2026-0001"));
    assert_eq!(reply.value().payee(), None);
}

#[test]
fn hkbse_submits_a_b2b_debit() {
    // [Messages C.10.2.6.2.2] HKBSE version 2, the elements of HKDSE; HIBSE
    // returns the order id.
    let mut session = debit_bank();
    let reply = with_tan(
        &mut session,
        DirectDebit::new(account(), document()).b2b(),
        [
            vector!("business/debit-b2b/02-order.request.fints"),
            vector!("business/debit-b2b/02-order.response.fints"),
            vector!("business/debit-b2b/03-tan.request.fints"),
            vector!("business/debit-b2b/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("B2B-2026-0001"));
}

#[test]
fn hkdme_states_the_sum_the_bank_requires() {
    // [Messages C.10.3.2.2.2] HKDME version 2: Summenfeld M ("Summenfeld
    // benötigt" = J in HIDMES), "Einzelbuchung gewünscht" left out (not
    // asked for; HIDMES does not allow it); HIDME returns the order id.
    let total = Amount { value: decimal(72, 0), currency: Currency::new("EUR").unwrap() };
    let mut session = debit_bank();
    let reply = with_tan(
        &mut session,
        BatchDirectDebit::new(account(), document()).total(total),
        [
            vector!("business/debit-batch/02-order.request.fints"),
            vector!("business/debit-batch/02-order.response.fints"),
            vector!("business/debit-batch/03-tan.request.fints"),
            vector!("business/debit-batch/03-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("BATCH-2026-0001"));
}

#[test]
fn hkdbs_lists_the_pending_debits_without_a_tan() {
    // [Messages C.10.2.5.4.6] HKDBS version 2 names the schemas of HIDBSS
    // ("Unterstützte SEPA pain messages"); no period, no limit (HIDBSS: N,
    // N); HIPINS `HKDBS:N`, so no HKTAN. HIDBS: the debit with its document,
    // order id, C-code 3 (Delete), changeable, state 1 (in Terminierung).
    let mut session = debit_bank();
    let listed = session.execute(
        ScheduledDebits::of(account()),
        vector!("business/debit-list/02-list.request.fints"),
        vector!("business/debit-list/02-list.response.fints"),
    );
    let listed = session.accepted(listed);
    assert_eq!(listed.touchdown(), None);
    let [debit] = listed.value().as_slice() else { panic!("expected one debit, got {}", listed.value().len()) };
    assert_eq!(debit.order_id().map(OrderId::as_str), Some("DEBIT-2026-0001"));
    assert_eq!(debit.document().bytes(), DOCUMENT);
    assert_eq!(debit.scheme(), DebitScheme::Core);
    assert_eq!(debit.cancellation(), Some(Cancellation::Delete));
    assert_eq!((debit.changeable(), debit.deletable()), (Some(true), None));
    assert_eq!(debit.status(), Some(PaymentStatus::Scheduled));
}

#[test]
fn hkdsl_cancels_the_listed_debit_with_a_tan() {
    // [Messages C.10.2.5.4.7] HKDSL: `kti`, the order id; descriptor and
    // document left out ("Senden der Auftragsdaten erforderlich" = N in
    // HIDSLS); no data segment answers.
    let mut session = debit_bank();
    let listed = session.execute(
        ScheduledDebits::of(account()),
        vector!("business/debit-cancel/02-list.request.fints"),
        vector!("business/debit-cancel/02-list.response.fints"),
    );
    let listed = session.accepted(listed);
    let reply = with_tan(
        &mut session,
        CancelDirectDebit::new(&listed.value()[0]),
        [
            vector!("business/debit-cancel/03-order.request.fints"),
            vector!("business/debit-cancel/03-order.response.fints"),
            vector!("business/debit-cancel/04-tan.request.fints"),
            vector!("business/debit-cancel/04-tan.response.fints"),
        ],
    );
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("DEBIT-2026-0001"));
}
