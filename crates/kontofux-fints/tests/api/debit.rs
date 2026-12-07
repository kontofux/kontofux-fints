//! SEPA direct debits: single and batch, CORE and B2B, the pending debits
//! listed, changed and cancelled, checked before sending and authorised by
//! the user (ARCHITECTURE §9.1, §9.3, §10.1; [Messages C.10.2.5, C.10.2.6,
//! C.10.3.2, C.10.3.3]). What the engine gives every order (challenges,
//! orders in doubt) is asserted once for a direct debit.

use kontofux_fints::Error;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::{DialogFate, NotOffered};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{
    BatchDirectDebit, CancelDebitBatch, CancelDirectDebit, DebitBatches, DebitScheme, DirectDebit, ModifyDirectDebit,
    OperationKind, ScheduledDebit, ScheduledDebits,
};
use kontofux_fints::outcome::OrderStage;
use kontofux_fints::sca::Challenge;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::OrderId;
use kontofux_fints::types::{Amount, Currency, Decimal};
use kontofux_fints_testkit::bank::{
    At, Fault, MockAccount, MockBank, MockDebitBatch, MockDirectDebit, PayeeOutcome, Scenario, Transaction,
};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, done, run, session, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_core_debit_is_executed_once_and_returns_the_order_id,
    a_b2b_debit_is_submitted_with_its_own_transaction,
    a_batch_is_submitted_as_one_with_its_total,
    a_b2b_batch_is_submitted_with_its_own_transaction,
    a_batch_states_the_documents_sum_where_the_bank_requires_one,
    a_stated_total_that_differs_from_the_document_is_refused_before_sending,
    a_stated_total_that_is_no_payable_sum_is_refused_before_sending,
    a_batch_with_faulty_positions_is_accepted_with_the_banks_codes,
    single_bookings_the_bank_does_not_allow_are_refused_before_sending,
    a_debit_is_authorised_with_a_tan,
    a_debit_goes_without_a_payee_check_at_a_bank_that_checks_transfers,
    a_debit_the_bank_lists_for_the_payee_check_goes_with_it,
    a_debit_the_bank_does_not_offer_is_refused_before_sending,
    a_debit_without_a_collection_agreement_is_refused_before_sending,
    a_debit_in_a_schema_the_bank_does_not_accept_is_refused_before_sending,
    a_transfer_schema_is_no_debit_schema,
    the_banks_rejection_keeps_its_return_codes,
    the_pending_debits_are_listed_with_their_documents,
    the_pending_b2b_debits_are_listed_separately,
    a_list_cut_into_pages_yields_every_debit_once,
    a_listed_debit_is_cancelled_by_its_order_id,
    a_listed_b2b_debit_is_cancelled_with_the_b2b_transaction,
    a_cancellation_carries_the_debit_where_the_bank_requires_it,
    a_debit_listed_without_an_order_id_cannot_be_cancelled,
    a_listed_debit_is_changed_to_a_new_document,
    a_change_in_another_schema_is_refused_before_sending,
    a_change_must_be_one_debit_of_the_listed_scheme,
    the_pending_batches_are_listed_by_their_totals,
    a_listed_batch_is_cancelled,
    a_listed_b2b_batch_is_cancelled_with_the_b2b_transaction,
    a_submitted_debit_is_listed_until_it_is_cancelled,
    the_older_segment_versions_work_alike,
    a_lost_answer_to_the_tan_of_a_debit_leaves_it_in_doubt,
    a_document_of_several_debits_is_no_single_debit,
    a_document_of_the_other_scheme_is_refused_before_sending,
);

/// The default bank, accepting the test schema of direct debits as well
/// ("SEPA Lastschrift Kunde-Bank" in HISPAS).
fn creditor_bank() -> Scenario {
    Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008(), fixtures::camt_052()])
}

fn document() -> kontofux_fints::op::SepaDocument {
    fixtures::debit_document(4_800, "BEITRAG-1")
}

fn debit() -> DirectDebit {
    DirectDebit::new(fixtures::account(), document()).with_reference(fixtures::order_ref(1))
}

/// The one order the bank executed, of `transaction`.
fn executed_once(bank: &MockBank, transaction: Transaction) -> String {
    let ledger = bank.ledger();
    assert_eq!(ledger.executed().len(), 1, "exactly one order executed");
    assert_eq!(ledger.executed()[0].transaction(), transaction);
    ledger.executed()[0].order_id().to_owned()
}

/// A pending CORE debit `id` of the user's account.
fn pending(id: &str, end_to_end: &str) -> MockDirectDebit {
    MockDirectDebit::new(fixtures::iban(fixtures::IBAN), id, fixtures::debit_document(4_800, end_to_end))
}

/// The pending CORE debits of the user's account, as the bank lists them.
fn listed<D: Driver>(access: &mut D) -> Vec<ScheduledDebit> {
    done(access.execute(&fixtures::credentials(), ScheduledDebits::of(fixtures::account()))).into_value()
}

/// Refused before anything was sent, the dialog alive.
fn refused_before_sending(bank: &MockBank, sent: usize, error: &Error) {
    assert_eq!(error.dialog(), DialogFate::Alive, "{error:?}");
    assert_eq!(flow::messages(bank), sent, "nothing was sent");
    assert!(bank.ledger().executed().is_empty());
}

fn a_core_debit_is_executed_once_and_returns_the_order_id<F: Flavour>() {
    // [Messages C.10.2.5.4.2] HIDSE: the order id, needed to change or
    // cancel the debit.
    let (bank, mut access) = session::<F>(creditor_bank());

    let receipt = run(&mut access, debit()).unwrap();

    let order_id = executed_once(&bank, Transaction::DirectDebit);
    assert_eq!(bank.ledger().executed()[0].document(), document().xml());
    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some(order_id.as_str()));
    assert!(receipt.value().payee().is_none());
}

fn a_b2b_debit_is_submitted_with_its_own_transaction<F: Flavour>() {
    // [Messages C.10.2.6.2] HKBSE for the SEPA-Firmenlastschrift.
    let (bank, mut access) = session::<F>(creditor_bank());
    let order = DirectDebit::new(fixtures::account(), fixtures::b2b_debit_document(125_000, "B2B-1")).b2b();
    assert_eq!(order.scheme(), DebitScheme::B2b);

    run(&mut access, order).unwrap();

    executed_once(&bank, Transaction::B2bDirectDebit);
}

fn a_batch_is_submitted_as_one_with_its_total<F: Flavour>() {
    // [Messages C.10.3.2.2] HKDME with the stated sum.
    let (bank, mut access) = session::<F>(creditor_bank());
    let document = fixtures::debit_batch_document(&[(4_800, "B-1"), (2_400, "B-2")]);
    let batch = BatchDirectDebit::new(fixtures::account(), document.clone()).total(fixtures::euros(7_200));

    let receipt = run(&mut access, batch).unwrap();

    let order_id = executed_once(&bank, Transaction::BatchDirectDebit);
    assert_eq!(bank.ledger().executed()[0].document(), document.xml());
    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some(order_id.as_str()));
}

fn a_b2b_batch_is_submitted_with_its_own_transaction<F: Flavour>() {
    // [Messages C.10.3.3.2] HKBME.
    let (bank, mut access) = session::<F>(creditor_bank());
    let document = fixtures::b2b_debit_batch_document(&[(100, "B-1")]);
    let batch = BatchDirectDebit::new(fixtures::account(), document).b2b();

    run(&mut access, batch).unwrap();

    executed_once(&bank, Transaction::B2bBatchDirectDebit);
}

fn a_batch_states_the_documents_sum_where_the_bank_requires_one<F: Flavour>() {
    // [Messages C.10.3.2.2.2] Summenfeld "M: „Summenfeld benötigt“ (BPD) =
    // „J“": without a stated total the document's own sum is the sum.
    let (bank, mut access) = session::<F>(creditor_bank().debit_control_sum_required(true));
    let batch = BatchDirectDebit::new(fixtures::account(), fixtures::debit_batch_document(&[(4_800, "B-1")]));

    run(&mut access, batch).unwrap();

    executed_once(&bank, Transaction::BatchDirectDebit);
}

fn a_stated_total_that_differs_from_the_document_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.3]: a control sum that does not match the debits makes
    // the bank reject the whole batch.
    let (bank, mut access) = session::<F>(creditor_bank());
    let sent = flow::messages(&bank);
    let batch = BatchDirectDebit::new(fixtures::account(), fixtures::debit_batch_document(&[(4_800, "B-1")]))
        .total(fixtures::euros(4_801));

    let error = access.execute(&fixtures::credentials(), batch).unwrap_err();

    assert!(matches!(error, Error::Invalid(EncodeError::Inconsistent { .. })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn a_stated_total_that_is_no_payable_sum_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.3.2.2.2] "Summenfeld" `btg`: the sum of the debits,
    // each at least 0.01 EUR in whole cents [DK Anlage 3 2.2.2.6 InstdAmt,
    // `ActiveOrHistoricCurrencyAndAmount_SDD`]. Zero, a fraction of a cent
    // or a negative total is the caller's mistake, refused as for transfers.
    let euro = |mantissa, scale| Amount { value: Decimal::new(mantissa, scale).unwrap(), currency: Currency::EUR };
    for total in [euro(0, 2), euro(48_001, 3), euro(-4_800, 2)] {
        let (bank, mut access) = session::<F>(creditor_bank());
        let sent = flow::messages(&bank);
        let batch =
            BatchDirectDebit::new(fixtures::account(), fixtures::debit_batch_document(&[(4_800, "B-1")])).total(total);

        let error = access.execute(&fixtures::credentials(), batch).unwrap_err();

        assert!(matches!(error, Error::Invalid(EncodeError::Invalid { field: "total" })), "{error:?}");
        refused_before_sending(&bank, sent, &error);
    }
}

fn a_batch_with_faulty_positions_is_accepted_with_the_banks_codes<F: Flavour>() {
    // [Messages C.10.3] "Für den Fall, dass ein oder mehrere Einzelaufträge
    // fehlerhaft sind und nicht bearbeitet werden, sollte der Code 3060 …
    // gemeldet werden. Für den Auftrag sollten die Rückmeldungscodes 3210
    // … bzw. 3220 (Auftrag ausgeführt, fehlerhafte Einzelpositionen)
    // genutzt werden": the batch is accepted, not rejected, and the user
    // must learn that some debits were not.
    let partly = ReturnCode::new(3220).unwrap();
    let scenario = creditor_bank().warning(partly, "Auftrag ausgeführt, fehlerhafte Einzelpositionen.");
    let (bank, mut access) = session::<F>(scenario);
    let document = fixtures::debit_batch_document(&[(4_800, "B-1"), (2_400, "B-2")]);

    let receipt = run(&mut access, BatchDirectDebit::new(fixtures::account(), document)).unwrap();

    let order_id = executed_once(&bank, Transaction::BatchDirectDebit);
    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some(order_id.as_str()));
    let kept = receipt.feedback().find(partly).expect("the bank's 3220");
    assert_eq!(kept.text(), "Auftrag ausgeführt, fehlerhafte Einzelpositionen.");
}

fn single_bookings_the_bank_does_not_allow_are_refused_before_sending<F: Flavour>() {
    // [Messages C.10.3.2.2] "Einzelbuchung gewünscht" "N: sonst".
    let (bank, mut access) = session::<F>(creditor_bank());
    let sent = flow::messages(&bank);
    let batch =
        BatchDirectDebit::new(fixtures::account(), fixtures::debit_batch_document(&[(100, "B-1")])).single_bookings();

    let error = access.execute(&fixtures::credentials(), batch).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn a_debit_is_authorised_with_a_tan<F: Flavour>() {
    // [PINTAN B.4.2.1.1]: the order goes with HKTAN process 4, the TAN
    // follows; the challenge carries the application's reference.
    let (bank, mut access) = session::<F>(creditor_bank());

    let challenge = flow::challenge(access.execute(&fixtures::credentials(), debit()));

    assert_eq!(challenge.reference(), Some(&fixtures::order_ref(1)));
    assert!(bank.ledger().executed().is_empty(), "nothing executed before the TAN");
    let Challenge::Tan(challenge) = challenge else { panic!("expected a TAN challenge, got {challenge:?}") };
    let step = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap();
    let receipt = flow::complete(&mut access, step).unwrap();
    assert!(receipt.value().order_id().is_some());
    executed_once(&bank, Transaction::DirectDebit);
}

fn a_debit_goes_without_a_payee_check_at_a_bank_that_checks_transfers<F: Flavour>() {
    // [VOP C.10.7.1, D "VOP-pflichtiger Zahlungsverkehrsauftrag"]: HKVPP
    // goes with the orders the bank lists in HIVPPS, its credit transfers
    // (as the mock bank lists them); a direct debit it does not list goes
    // without HKVPP (debit files are "grundsätzlich nicht VOP-pflichtig",
    // [VOP E.8.3.3]).
    let (bank, mut access) = session::<F>(creditor_bank().payee_check(PayeeOutcome::Match));

    let receipt = run(&mut access, debit()).unwrap();

    assert!(receipt.value().payee().is_none());
    assert!(bank.ledger().messages().iter().all(|message| !message.contains("HKVPP")));
    executed_once(&bank, Transaction::DirectDebit);
}

fn a_debit_the_bank_lists_for_the_payee_check_goes_with_it<F: Flavour>() {
    // [VOP C.10.7.1, D "VOP-pflichtiger Zahlungsverkehrsauftrag"]: HKVPP
    // goes with every order the bank lists in HIVPPS. Debit files are
    // "grundsätzlich nicht VOP-pflichtig" [VOP E.8.3.3], but a bank that
    // lists HKDSE gets the check with it, as for a transfer, and the
    // result travels with the receipt.
    let scenario = creditor_bank().payee_check(PayeeOutcome::Match).debit_payee_check(true);
    let (bank, mut access) = session::<F>(scenario);

    let receipt = run(&mut access, debit()).unwrap();

    assert!(receipt.value().payee().is_some(), "{receipt:?}");
    let checked = bank.ledger().messages().iter().any(|message| message.contains("HKVPP") && message.contains("HKDSE"));
    assert!(checked, "HKVPP went with HKDSE");
    executed_once(&bank, Transaction::DirectDebit);
}

fn a_debit_the_bank_does_not_offer_is_refused_before_sending<F: Flavour>() {
    let (bank, mut access) = session::<F>(creditor_bank().not_offered(Transaction::DirectDebit));
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), debit()).unwrap_err();

    let expected = Transaction::DirectDebit.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::Transaction { segment }) if *segment == expected),
        "{error:?}"
    );
    refused_before_sending(&bank, sent, &error);
}

fn a_debit_without_a_collection_agreement_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.2.5] "Sofern diese Voraussetzung nicht gegeben ist, ist
    // dem Kunden in den UPD die Ausführung dieses Geschäftsvorfalls nicht zu
    // gestatten."
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(Transaction::DirectDebit);
    let (bank, mut access) = session::<F>(creditor_bank().accounts(vec![account]));
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), debit()).unwrap_err();

    let expected = Transaction::DirectDebit.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::NotPermitted { segment }) if *segment == expected),
        "{error:?}"
    );
    refused_before_sending(&bank, sent, &error);
}

fn a_debit_in_a_schema_the_bank_does_not_accept_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.2.5.4.2] "Erlaubtes „SEPA Lastschrift Kunde-Bank“-Schema
    // lt. HISPAS" (or the transaction's own list, version 2).
    let scenario = Scenario::new();
    let (bank, mut access) = session::<F>(scenario.debit_version(1));
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), debit()).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn a_transfer_schema_is_no_debit_schema<F: Flavour>() {
    // A pain.001 the bank lists is not a "SEPA Lastschrift Kunde-Bank"
    // schema: a direct debit under it is refused.
    let (bank, mut access) = session::<F>(creditor_bank());
    let sent = flow::messages(&bank);
    let transfer_document = fixtures::transfer_document(4_800, "E2E-1");

    let error =
        access.execute(&fixtures::credentials(), DirectDebit::new(fixtures::account(), transfer_document)).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn the_banks_rejection_keeps_its_return_codes<F: Flavour>() {
    // [Messages C.10.2.5.4.2] 9210 "Mindestzeitraum bis zum
    // Ausführungstermin überschritten": the bank's check of the lead time.
    let code = kontofux_fints::feedback::ReturnCode::new(9210).unwrap();
    let scenario = creditor_bank().reject(Transaction::DirectDebit, code, "Mindestzeitraum überschritten.");
    let (bank, mut access) = session::<F>(scenario);

    let error = run(&mut access, debit()).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("expected a rejection, got {error:?}") };
    assert!(rejection.feedback().contains(code));
    assert!(bank.ledger().executed().is_empty());
}

fn the_pending_debits_are_listed_with_their_documents<F: Flavour>() {
    // [Messages C.10.2.5.4.6] one HIDBS per pending debit: document, order
    // id, what may be done with it.
    let scenario = creditor_bank().pending_debit(pending("D-1", "E-1")).pending_debit(pending("D-2", "E-2"));
    let (_bank, mut access) = session::<F>(scenario);

    let debits = listed(&mut access);

    let ids: Vec<_> = debits.iter().map(|debit| debit.order_id().map(OrderId::as_str)).collect();
    assert_eq!(ids, [Some("D-1"), Some("D-2")]);
    assert_eq!(debits[0].document().bytes(), fixtures::debit_document(4_800, "E-1").xml());
    assert_eq!(debits[0].scheme(), DebitScheme::Core);
    assert_eq!(debits[0].changeable(), Some(true));
}

fn the_pending_b2b_debits_are_listed_separately<F: Flavour>() {
    // [Messages C.10.2.6.2.5] HKBBS lists the B2B debits; HKDBS the CORE ones.
    let scenario = creditor_bank().pending_debit(pending("D-1", "E-1")).pending_debit(pending("B-1", "E-2").b2b());
    let (_bank, mut access) = session::<F>(scenario);

    let b2b =
        done(access.execute(&fixtures::credentials(), ScheduledDebits::of(fixtures::account()).b2b())).into_value();

    assert_eq!(b2b.iter().map(|debit| debit.order_id().map(OrderId::as_str)).collect::<Vec<_>>(), [Some("B-1")]);
    assert_eq!(b2b[0].scheme(), DebitScheme::B2b);
    assert_eq!(listed(&mut access).len(), 1);
}

fn a_list_cut_into_pages_yields_every_debit_once<F: Flavour>() {
    // [Formals B.6.3] touchdown paging, as for every transaction.
    let mut scenario = creditor_bank().pending_debits_per_page(2);
    for n in 1..=5 {
        scenario = scenario.pending_debit(pending(&format!("D-{n}"), &format!("E-{n}")));
    }
    let (_bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let mut request = ScheduledDebits::of(fixtures::account());
    let mut ids = Vec::new();
    loop {
        let page = done(access.execute(&credentials, request.clone()));
        ids.extend(page.value().iter().map(|debit| debit.order_id().unwrap().as_str().to_owned()));
        match page.touchdown() {
            Some(touchdown) => request = kontofux_fints::op::Paged::continue_from(&request, touchdown.clone()),
            None => break,
        }
    }

    assert_eq!(ids, ["D-1", "D-2", "D-3", "D-4", "D-5"]);
}

fn a_listed_debit_is_cancelled_by_its_order_id<F: Flavour>() {
    // [Messages C.10.2.5.4.7] HKDSL with the order id of the listing.
    let (bank, mut access) = session::<F>(creditor_bank().pending_debit(pending("D-1", "E-1")));
    let debits = listed(&mut access);

    let receipt = run(&mut access, CancelDirectDebit::new(&debits[0])).unwrap();

    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some("D-1"));
    assert_eq!(executed_once(&bank, Transaction::CancelDirectDebit), "D-1");
    assert!(listed(&mut access).is_empty(), "no longer pending");
}

fn a_listed_b2b_debit_is_cancelled_with_the_b2b_transaction<F: Flavour>() {
    // [Messages C.10.2.6.2.6] a B2B debit is cancelled with HKBSL, not with
    // the CORE transaction HKDSL [Messages C.10.2.5.4.7]: the scheme of the
    // listing decides.
    let document = fixtures::b2b_debit_document(125_000, "E-1");
    let debit = MockDirectDebit::new(fixtures::iban(fixtures::IBAN), "B-1", document).b2b();
    let (bank, mut access) = session::<F>(creditor_bank().pending_debit(debit));
    let credentials = fixtures::credentials();
    let b2b = done(access.execute(&credentials, ScheduledDebits::of(fixtures::account()).b2b())).into_value();

    run(&mut access, CancelDirectDebit::new(&b2b[0])).unwrap();

    assert_eq!(executed_once(&bank, Transaction::CancelB2bDirectDebit), "B-1");
}

fn a_cancellation_carries_the_debit_where_the_bank_requires_it<F: Flavour>() {
    // [Messages C.10.2.5.4.7] "Senden der Auftragsdaten erforderlich" = J:
    // descriptor and document as the bank listed them.
    let scenario = creditor_bank().pending_debit(pending("D-1", "E-1")).debit_cancel_needs_order_data(true);
    let (bank, mut access) = session::<F>(scenario);
    let debits = listed(&mut access);

    run(&mut access, CancelDirectDebit::new(&debits[0])).unwrap();

    assert_eq!(executed_once(&bank, Transaction::CancelDirectDebit), "D-1");
    assert_eq!(bank.ledger().executed()[0].document(), fixtures::debit_document(4_800, "E-1").xml());
}

fn a_debit_listed_without_an_order_id_cannot_be_cancelled<F: Flavour>() {
    // [Messages C.10.2.5.4.7] HKDSL Auftragsidentifikation M: "Dieser
    // Geschäftsvorfall darf … nur angeboten werden, wenn es eine
    // Auftragsidentifikation unterstützt". The mock lists a debit whose id
    // is empty as one without.
    let (bank, mut access) = session::<F>(creditor_bank().pending_debit(pending("", "E-1")));
    let debits = listed(&mut access);
    assert_eq!(debits[0].order_id(), None);
    let sent = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), CancelDirectDebit::new(&debits[0])).unwrap_err();

    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "order_id" })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn a_listed_debit_is_changed_to_a_new_document<F: Flavour>() {
    // [Messages C.10.2.5.4.4] HKDSA: the whole new debit and the order id;
    // HIDSA names the id of the changed debit.
    let (bank, mut access) = session::<F>(creditor_bank().pending_debit(pending("D-1", "E-1")));
    let debits = listed(&mut access);
    let changed = fixtures::debit_document(5_000, "E-1");

    let receipt = run(&mut access, ModifyDirectDebit::new(&debits[0], changed.clone())).unwrap();

    assert!(receipt.value().order_id().is_some());
    executed_once(&bank, Transaction::ModifyDirectDebit);
    assert_eq!(bank.ledger().executed()[0].document(), changed.xml());
    let after = listed(&mut access);
    assert_eq!(after[0].document().bytes(), changed.xml());
}

fn a_change_must_be_one_debit_of_the_listed_scheme<F: Flavour>() {
    // [Messages C.10.2.5.4.4] the change carries the whole new debit: one
    // transaction, and of the scheme the debit was listed under, as a new
    // single debit must be.
    let scenario = creditor_bank().pending_debit(pending("D-1", "E-1"));
    let (bank, mut access) = session::<F>(scenario);
    let debits = listed(&mut access);
    let sent = flow::messages(&bank);
    let credentials = fixtures::credentials();

    let several = fixtures::debit_document(5_000, "E-1").with_transactions(2);
    let error = access.execute(&credentials, ModifyDirectDebit::new(&debits[0], several)).unwrap_err();
    assert!(matches!(error, Error::Invalid(EncodeError::Inconsistent { field: "debits" })), "{error:?}");
    let b2b = fixtures::debit_document(5_000, "E-1").with_debit_scheme(DebitScheme::B2b);
    let error = access.execute(&credentials, ModifyDirectDebit::new(&debits[0], b2b)).unwrap_err();
    assert!(matches!(error, Error::Invalid(EncodeError::Inconsistent { field: "local_instrument" })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn a_change_in_another_schema_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.2.5.4.4] "In der Kundennachricht muss zwingend das
    // gleiche pain message-Schema verwendet werden, welches zuvor in der
    // Bestandsabfrage durch das Kreditinstitut geliefert wurde."
    let scenario = creditor_bank().pending_debit(pending("D-1", "E-1"));
    let (bank, mut access) = session::<F>(scenario);
    let debits = listed(&mut access);
    let sent = flow::messages(&bank);
    let other = kontofux_fints::op::SepaDocument::new(
        kontofux_fints::types::SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.008.001.02").unwrap(),
        b"<Document/>".to_vec(),
    );

    let error = access.execute(&fixtures::credentials(), ModifyDirectDebit::new(&debits[0], other)).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn the_pending_batches_are_listed_by_their_totals<F: Flavour>() {
    // [Messages C.10.3.2.2.4] HIDMB: order id, account, dates, count, sum.
    let batch = MockDebitBatch::new(
        fixtures::iban(fixtures::IBAN),
        "BATCH-1",
        fixtures::date(1, 2),
        fixtures::date(1, 9),
        2,
        fixtures::euros(7_200),
    );
    let (_bank, mut access) = session::<F>(creditor_bank().pending_debit_batch(batch));

    let batches = done(access.execute(&fixtures::credentials(), DebitBatches::of(fixtures::account()))).into_value();

    let [listed] = batches.as_slice() else { panic!("one batch, got {batches:?}") };
    assert_eq!(listed.order_id().as_str(), "BATCH-1");
    assert_eq!((listed.submitted(), listed.collection()), (fixtures::date(1, 2), fixtures::date(1, 9)));
    assert_eq!((listed.count(), listed.total()), (2, fixtures::euros(7_200)));
}

fn a_listed_batch_is_cancelled<F: Flavour>() {
    // [Messages C.10.3.2.2.5] HKDML with the data of the listing.
    let batch = MockDebitBatch::new(
        fixtures::iban(fixtures::IBAN),
        "BATCH-1",
        fixtures::date(1, 2),
        fixtures::date(1, 9),
        2,
        fixtures::euros(7_200),
    );
    let (bank, mut access) = session::<F>(creditor_bank().pending_debit_batch(batch));
    let credentials = fixtures::credentials();
    let batches = done(access.execute(&credentials, DebitBatches::of(fixtures::account()))).into_value();

    let receipt = run(&mut access, CancelDebitBatch::new(&batches[0])).unwrap();

    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some("BATCH-1"));
    assert_eq!(executed_once(&bank, Transaction::CancelDebitBatch), "BATCH-1");
    assert!(done(access.execute(&credentials, DebitBatches::of(fixtures::account()))).value().is_empty());
}

fn a_listed_b2b_batch_is_cancelled_with_the_b2b_transaction<F: Flavour>() {
    // [Messages C.10.3.3.2.3, C.10.3.3.2.4] HKBMB lists the B2B batches,
    // HKBML cancels one of them.
    let batch = MockDebitBatch::new(
        fixtures::iban(fixtures::IBAN),
        "B2B-BATCH-1",
        fixtures::date(1, 2),
        fixtures::date(1, 9),
        1,
        fixtures::euros(125_000),
    )
    .b2b();
    let (bank, mut access) = session::<F>(creditor_bank().pending_debit_batch(batch));
    let credentials = fixtures::credentials();
    let batches = done(access.execute(&credentials, DebitBatches::of(fixtures::account()).b2b())).into_value();
    assert_eq!(batches[0].scheme(), DebitScheme::B2b);

    run(&mut access, CancelDebitBatch::new(&batches[0])).unwrap();

    assert_eq!(executed_once(&bank, Transaction::CancelB2bDebitBatch), "B2B-BATCH-1");
}

fn a_submitted_debit_is_listed_until_it_is_cancelled<F: Flavour>() {
    // The order id of the receipt is the one of the listing, and a
    // cancelled debit is no longer pending [Messages C.10.2.5.4.1].
    let (_bank, mut access) = session::<F>(creditor_bank());
    let receipt = run(&mut access, debit()).unwrap();
    let order_id = receipt.value().order_id().unwrap().as_str().to_owned();

    let debits = listed(&mut access);
    assert_eq!(
        debits.iter().map(|debit| debit.order_id().map(OrderId::as_str)).collect::<Vec<_>>(),
        [Some(order_id.as_str())]
    );

    run(&mut access, CancelDirectDebit::new(&debits[0])).unwrap();
    assert!(listed(&mut access).is_empty());
}

fn the_older_segment_versions_work_alike<F: Flavour>() {
    // Version 1 of HKDSE, HKDME and HKDBS [Messages C.10.2.5.4.1,
    // C.10.3.2.2.1, C.10.2.5.4.5]: the same elements, other parameters.
    let (bank, mut access) = session::<F>(creditor_bank().debit_version(1));

    run(&mut access, debit()).unwrap();
    let batch = BatchDirectDebit::new(fixtures::account(), fixtures::debit_batch_document(&[(100, "B-1")]));
    run(&mut access, batch).unwrap();

    assert_eq!(bank.ledger().executed().len(), 2);
    assert_eq!(listed(&mut access).len(), 1, "the single debit is pending");
}

fn a_lost_answer_to_the_tan_of_a_debit_leaves_it_in_doubt<F: Flavour>() {
    // ARCHITECTURE §11.1: a debit is an order like a transfer; its lost
    // answer makes it indeterminate, recorded with its kind and reference.
    let bank = MockBank::new(creditor_bank().fault(At::Authorisation, Fault::ConnectionLost(Delivery::Unknown)));
    let mut access = F::load(bank.setup(), &bank, MemoryStore::new()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    let challenge = tan(access.execute(&fixtures::credentials(), debit()));

    let error = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    let in_doubt = access.orders_in_doubt();
    assert_eq!(in_doubt.len(), 1);
    assert_eq!(in_doubt[0].order().kind(), OperationKind::DirectDebit);
    assert_eq!(in_doubt[0].order().stage(), OrderStage::Authorisation);
    assert_eq!(in_doubt[0].reference(), Some(&fixtures::order_ref(1)));
}

fn a_document_of_several_debits_is_no_single_debit<F: Flavour>() {
    // [Messages C.10.2.5 "SEPA-Einzellastschriften", C.10.2.6]: `HKDSE` and
    // `HKBSE` submit one debit; several are a batch (`HKDME`, `HKBME`
    // [Messages C.10.3.2, C.10.3.3]), with its own parameters and total. The
    // count is the one the document's writer states (`NbOfTxs`).
    let (bank, mut access) = session::<F>(creditor_bank());
    let sent = flow::messages(&bank);
    let document = fixtures::debit_batch_document(&[(4_800, "B-1"), (1_200, "B-2")]);
    assert_eq!(document.transactions(), Some(2));

    let error = access.execute(&fixtures::credentials(), DirectDebit::new(fixtures::account(), document));

    let error = error.unwrap_err();
    assert!(matches!(error, Error::Invalid(EncodeError::Inconsistent { field: "debits" })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}

fn a_document_of_the_other_scheme_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.2.5.4.1, C.10.3.2.2.1] "Als LocalInstrumentSEPACode
    // <LclInstrm><Cd> ist lediglich CORE für die SEPA-Basislastschrift
    // erlaubt"; [C.10.2.6.2.1, C.10.3.3.2.1] "lediglich B2B für die
    // SEPA-Firmenlastschrift". The instrument is the one the document's
    // writer states.
    let (core, b2b) = (fixtures::debit_document(4_800, "D-1"), fixtures::b2b_debit_document(4_800, "D-1"));
    assert_eq!((core.debit_scheme(), b2b.debit_scheme()), (Some(DebitScheme::Core), Some(DebitScheme::B2b)));
    refused_for_its_instrument::<F, _>(DirectDebit::new(fixtures::account(), b2b));
    refused_for_its_instrument::<F, _>(DirectDebit::new(fixtures::account(), core).b2b());
    let batch = fixtures::debit_batch_document(&[(4_800, "B-1")]);
    refused_for_its_instrument::<F, _>(BatchDirectDebit::new(fixtures::account(), batch).b2b());
}

/// Executes `order` and checks that it was refused before sending because
/// its document's local instrument is not the order's scheme.
fn refused_for_its_instrument<F: Flavour, O: kontofux_fints::op::Operation + std::fmt::Debug>(order: O) {
    let (bank, mut access) = session::<F>(creditor_bank());
    let sent = flow::messages(&bank);
    let error = access.execute(&fixtures::credentials(), order).unwrap_err();
    assert!(matches!(error, Error::Invalid(EncodeError::Inconsistent { field: "local_instrument" })), "{error:?}");
    refused_before_sending(&bank, sent, &error);
}
