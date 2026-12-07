//! Transfers from plain fields, in two steps (docs/API.md §3.5): `prepare_*`
//! writes the payment document in the pain.001 schema the bank accepts and
//! checks everything before anything is sent; `submit` sends exactly that,
//! as a transfer, an instant payment, a scheduled transfer or a batch
//! (README; GUIDE "Paying"; [Messages C.10.2.1], [Messages C.10.2.2.1],
//! [Messages C.10.2.9.1], [Messages C.10.3.1]).

use kontofux_fints::error::NotOffered;
use kontofux_fints::types::SepaDescriptor;
use kontofux_fints_banking::statement::WriteError;
use kontofux_fints_banking::{BatchOptions, Error, Field, FieldProblem, OrderKind, Speed, Transfer};
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, decoupled, finish, logged_in, messages, ready};
use crate::support::{Facade, Flavour};

fn transfer() -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban("DE84000000009876543210"), fixtures::euros(1250))
        .purpose("Rechnung 42")
        .end_to_end_id("RE-42")
}

fn executed_document(mock: &MockBank) -> String {
    let ledger = mock.ledger();
    assert_eq!(ledger.executed().len(), 1, "exactly one order executed");
    String::from_utf8(ledger.executed()[0].document().to_vec()).unwrap()
}

fn descriptor(name: &str) -> SepaDescriptor {
    SepaDescriptor::new(name).unwrap()
}

both_facades!(
    plain_fields_become_the_order_the_bank_executes,
    a_prepared_order_shows_what_will_be_sent_and_sends_nothing,
    the_receipt_carries_the_banks_order_id_and_processing_reference,
    an_instant_transfer_is_submitted_as_an_instant_payment,
    a_dated_transfer_is_submitted_as_a_scheduled_transfer,
    a_date_outside_the_lead_days_is_refused_naming_the_range,
    a_batch_is_one_document_with_every_transfer,
    end_to_end_ids_in_a_batch_must_be_unique,
    an_empty_batch_is_refused,
    the_newest_schema_both_sides_know_is_written,
    an_older_schema_is_written_where_the_bank_accepts_only_that,
    a_bank_without_a_usable_schema_gets_nothing,
    an_amount_not_in_euro_is_refused,
    a_field_the_format_does_not_allow_is_refused_before_anything_is_sent,
    a_transaction_the_bank_does_not_offer_is_refused_with_the_dialog_open,
    an_order_prepared_under_other_parameters_is_stale,
    a_decoupled_approval_is_polled_with_resume,
    the_document_names_its_schema_location,
    an_executed_order_with_a_gap_diagnostic_is_its_receipt,
);

fn plain_fields_become_the_order_the_bank_executes<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    flow::transferred(&mut bank, &account, &transfer());

    assert_eq!(mock.ledger().executed()[0].transaction(), Transaction::CreditTransfer);
    let document = executed_document(&mock);
    for field in [fixtures::IBAN, "DE84000000009876543210", fixtures::PAYEE, "12.50", "RE-42", "Rechnung 42"] {
        assert!(document.contains(field), "{field} missing in {document}");
    }
}

fn a_prepared_order_shows_what_will_be_sent_and_sends_nothing<F: Flavour>() {
    let (mock, mut bank) = ready::<F>(Scenario::new());
    let account = bank.known_accounts()[0].clone();
    let sent = messages(&mock);

    let order = bank.prepare_transfer(&account, &transfer(), Speed::Standard).unwrap();

    assert_eq!(messages(&mock), sent, "preparing sends nothing, also without a login");
    let summary = order.summary();
    assert_eq!(summary.kind(), OrderKind::Transfer);
    assert_eq!(summary.ordering_name(), fixtures::HOLDER);
    assert_eq!(summary.total(), Some(fixtures::euros(1250)));
    let [payment] = summary.payments() else { panic!("one payment") };
    assert_eq!((payment.name(), payment.iban().as_str()), (fixtures::PAYEE, "DE84000000009876543210"));
    let debug = format!("{order:?}");
    assert!(!debug.contains(fixtures::PAYEE) && !debug.contains("DE84"), "redacted: {debug}");
}

fn the_receipt_carries_the_banks_order_id_and_processing_reference<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let receipt = flow::transferred(&mut bank, &account, &transfer());

    assert_eq!(receipt.value().processing_reference(), Some(mock.ledger().executed()[0].order_id()));
}

fn an_instant_transfer_is_submitted_as_an_instant_payment<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let order = bank.prepare_transfer(&account, &transfer(), Speed::Instant).unwrap();
    assert_eq!(order.summary().kind(), OrderKind::InstantTransfer);
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed()[0].transaction(), Transaction::InstantTransfer);
}

fn a_dated_transfer_is_submitted_as_a_scheduled_transfer<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let order = bank.prepare_scheduled_transfer(&account, &transfer(), fixtures::date(2, 1)).unwrap();
    assert_eq!(order.summary().execution_date(), Some(fixtures::date(2, 1)));
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed()[0].transaction(), Transaction::ScheduledTransfer);
    assert!(executed_document(&mock).contains("2026-02-01"), "the requested execution date");
}

fn a_date_outside_the_lead_days_is_refused_naming_the_range<F: Flavour>() {
    // The fixtures' today is 2026-01-02; the mock bank's HICSES
    // allows from one to 90 days ahead.
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let (earliest, latest) = match bank.prepare_scheduled_transfer(&account, &transfer(), fixtures::date(1, 2)) {
        Err(Error::DateOutOfRange { earliest, latest }) => (earliest, latest),
        other => panic!("{other:?}"),
    };

    assert!(earliest > fixtures::date(1, 2), "{earliest}");
    let latest = latest.expect("the bank's furthest date");
    assert!(latest.checked_add_days(1).is_some_and(|after| {
        matches!(bank.prepare_scheduled_transfer(&account, &transfer(), after), Err(Error::DateOutOfRange { .. }))
    }));
    assert!(bank.prepare_scheduled_transfer(&account, &transfer(), latest).is_ok());
    assert_eq!(messages(&mock), sent);
}

fn a_batch_is_one_document_with_every_transfer<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let second = Transfer::new("Erika Mustermann", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(700));

    let order = bank.prepare_batch(&account, &[transfer(), second], BatchOptions::new().single_bookings()).unwrap();
    assert_eq!(order.summary().total(), Some(fixtures::euros(1950)));
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed()[0].transaction(), Transaction::BatchTransfer);
    let document = executed_document(&mock);
    assert!(document.contains("<NbOfTxs>2</NbOfTxs>") && document.contains("Erika Mustermann"), "{document}");
}

fn end_to_end_ids_in_a_batch_must_be_unique<F: Flavour>() {
    // The status report names a transaction by its id.
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let error = bank.prepare_batch(&account, &[transfer(), transfer()], BatchOptions::new()).unwrap_err();

    let Error::Field(field) = &error else { panic!("{error:?}") };
    assert_eq!(
        (field.field(), field.transaction(), field.problem()),
        (Field::EndToEndId, Some(1), &FieldProblem::Duplicate)
    );
}

fn an_empty_batch_is_refused<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    let error = bank.prepare_batch(&account, &[], BatchOptions::new()).unwrap_err();

    assert!(matches!(&error, Error::Field(field) if field.field() == Field::Transactions), "{error:?}");
}

fn the_newest_schema_both_sides_know_is_written<F: Flavour>() {
    let offered = vec![
        descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03"),
        descriptor(fixtures::PAIN_001),
        fixtures::camt_052(),
    ];
    let (mock, mut bank) = logged_in::<F>(Scenario::new().sepa_descriptors(offered));
    let account = flow::first_account(&mut bank);

    flow::transferred(&mut bank, &account, &transfer());

    assert!(executed_document(&mock).contains("pain.001.001.09"));
}

fn an_older_schema_is_written_where_the_bank_accepts_only_that<F: Flavour>() {
    let offered = vec![descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03"), fixtures::camt_052()];
    let (mock, mut bank) = logged_in::<F>(Scenario::new().sepa_descriptors(offered));
    let account = flow::first_account(&mut bank);

    flow::transferred(&mut bank, &account, &transfer());

    let document = executed_document(&mock);
    assert!(document.contains("pain.001.001.03") && !document.contains("pain.001.001.09"));
}

fn a_bank_without_a_usable_schema_gets_nothing<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().sepa_descriptors(vec![fixtures::camt_052()]));
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let result = bank.prepare_transfer(&account, &transfer(), Speed::Standard);

    assert!(matches!(result, Err(Error::NotOffered(NotOffered::NotAllowed { .. }))), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn an_amount_not_in_euro_is_refused<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let francs = kontofux_fints_banking::Amount::new(
        kontofux_fints_banking::Decimal::new(1250, 2).unwrap(),
        kontofux_fints_banking::Currency::new("CHF").unwrap(),
    );
    let swiss = Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), francs);

    let error = bank.prepare_transfer(&account, &swiss, Speed::Standard).unwrap_err();

    assert!(matches!(&error, Error::Field(field) if field.problem() == &FieldProblem::NotEuro), "{error:?}");
}

fn a_field_the_format_does_not_allow_is_refused_before_anything_is_sent<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let zero = Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(0));

    let result = bank.prepare_transfer(&account, &zero, Speed::Standard);

    assert!(matches!(result, Err(Error::Document(WriteError::Amount))), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn a_transaction_the_bank_does_not_offer_is_refused_with_the_dialog_open<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().not_offered(Transaction::InstantTransfer));
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let error = bank.prepare_transfer(&account, &transfer(), Speed::Instant).unwrap_err();

    let expected = Transaction::InstantTransfer.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::Transaction { segment }) if *segment == expected),
        "{error:?}"
    );
    assert_eq!(messages(&mock), sent);
    assert!(bank.is_logged_in());
}

fn an_order_prepared_under_other_parameters_is_stale<F: Flavour>() {
    // A prepared order is bound to the parameter data it was checked
    // against (docs/API.md §3.5): another access is another binding.
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_transfer(&account, &transfer(), Speed::Standard).unwrap();
    let other = MockBank::new(Scenario::new().user(kontofux_fints::types::UserId::new("other").unwrap()));
    let mut elsewhere = F::bank(&other, crate::support::prepared(&other));
    flow::login(&mut elsewhere);

    let result = elsewhere.submit(&fixtures::credentials(), order);

    assert!(matches!(result, Err(Error::Stale)), "{result:?}");
    assert!(other.ledger().executed().is_empty());
}

fn a_decoupled_approval_is_polled_with_resume<F: Flavour>() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let (mock, mut bank) = logged_in::<F>(Scenario::new().tan_method(method));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();

    let mut challenge = decoupled(flow::transfer(&mut bank, &account, &transfer(), Speed::Standard));
    let receipt = loop {
        match bank.resume(&credentials, challenge.poll()).unwrap() {
            kontofux_fints_banking::Step::Done(receipt) => break receipt,
            step => challenge = decoupled(Ok::<_, Error>(step)),
        }
    };

    assert!(receipt.value().processing_reference().is_some());
    assert_eq!(mock.ledger().status_requests(), 2);
}

fn the_document_names_its_schema_location<F: Flavour>() {
    // As every example of the DFÜ agreement.
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    flow::transferred(&mut bank, &account, &transfer());

    assert!(executed_document(&mock).contains("xsi:schemaLocation="), "{}", executed_document(&mock));
}

fn an_executed_order_with_a_gap_diagnostic_is_its_receipt<F: Flavour>() {
    // The bank executed the order; a 3040 without a point
    // for the message [Formals B.6.3] is a diagnostic of the reply, never an
    // error whose order fate says "not executed".
    use kontofux_fints::feedback::{Diagnostic, ReturnCode};
    use kontofux_fints_testkit::bank::{At, Reshape, Sca, Target};
    let cut = Reshape::add(Target::Message, ReturnCode::TOUCHDOWN);
    let scenario = Scenario::new()
        .sca(Transaction::CreditTransfer, Sca::Exempt)
        .reshape(At::Transaction(Transaction::CreditTransfer), [cut]);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);

    let receipt = flow::transferred(&mut bank, &account, &transfer());

    assert!(receipt.diagnostics().iter().any(|diagnostic| matches!(diagnostic, Diagnostic::Incomplete(_))));
    assert_eq!(mock.ledger().executed().len(), 1);
}
