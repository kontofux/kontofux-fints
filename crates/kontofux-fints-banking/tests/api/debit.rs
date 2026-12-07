//! Direct debits from plain fields: the pain.008 document is written in the
//! schema the bank accepts and submitted as a single debit or a batch, CORE
//! or B2B; everything is checked before anything is sent, with the
//! character set policy of transfers (README; ARCHITECTURE §16.1; [Messages
//! C.10.2.5.4, C.10.2.6.2, C.10.3.2.2, C.10.3.3.2]).

use kontofux_fints::error::NotOffered;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::{Date, OrderRef, SepaDescriptor};
use kontofux_fints_banking::SequenceType;
use kontofux_fints_banking::statement::WriteError;
use kontofux_fints_banking::{Amount, Currency, DebitCollection, Decimal, DirectDebit, Error, Field, FieldProblem};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, finish, logged_in, login, messages, tan};
use crate::support::{Facade, Flavour, prepared};

/// A member's fee of 48.00 EUR from the testkit's payee as debtor.
fn fee() -> DirectDebit {
    DirectDebit::new(
        fixtures::PAYEE,
        fixtures::iban("DE84000000009876543210"),
        fixtures::euros(48_00),
        "MANDAT-1",
        signed(),
    )
    .purpose("Beitrag 2027")
    .end_to_end_id("BEITRAG-1")
}

fn signed() -> Date {
    Date::new(2025, 3, 1).unwrap()
}

/// A core collection on 9 January 2026 by the Bundesbank's test creditor.
fn collection() -> DebitCollection {
    DebitCollection::new(fixtures::CREDITOR_ID, fixtures::date(1, 9))
}

/// The default bank, accepting the test schema of direct debits as well
/// ("SEPA Lastschrift Kunde-Bank" in HISPAS).
fn creditor_bank() -> Scenario {
    Scenario::new().sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008(), fixtures::camt_052()])
}

/// The document of the one order the bank executed, as text.
fn executed_document(mock: &MockBank, transaction: Transaction) -> String {
    let ledger = mock.ledger();
    assert_eq!(ledger.executed().len(), 1, "exactly one order executed");
    assert_eq!(ledger.executed()[0].transaction(), transaction);
    String::from_utf8(ledger.executed()[0].document().to_vec()).unwrap()
}

both_facades!(
    plain_fields_become_the_debit_the_bank_executes,
    the_receipt_carries_the_banks_order_id,
    a_b2b_collection_is_submitted_as_a_b2b_debit,
    the_sequence_type_is_written_as_asked,
    several_debits_become_one_batch_with_their_sum,
    an_empty_batch_is_refused_before_anything_is_sent,
    the_newest_debit_schema_both_sides_know_is_written,
    a_bank_without_a_debit_schema_gets_nothing,
    an_invalid_creditor_identifier_is_refused_before_anything_is_sent,
    a_mandate_reference_against_the_rules_is_refused_naming_it,
    an_amount_beyond_whole_cents_is_refused_before_anything_is_sent,
    the_purpose_is_converted_and_the_name_kept,
    a_name_outside_the_german_set_is_refused,
    a_debit_the_bank_does_not_offer_passes_through_with_the_dialog_open,
    the_reference_of_the_collection_names_the_order_in_doubt,
    a_collection_in_doubt_is_recorded_under_its_reference,
);

fn plain_fields_become_the_debit_the_bank_executes<F: Flavour>() {
    // [Messages C.10.2.5.4.2] HKDSE with the pain.008 document: creditor
    // (the account), creditor identifier, collection date, mandate, debtor.
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);

    let step = flow::debit(&mut bank, &account, &collection(), &fee()).unwrap();
    finish(&mut bank, step).unwrap();

    let document = executed_document(&mock, Transaction::DirectDebit);
    for field in [
        fixtures::IBAN,
        fixtures::PAYEE_IBAN,
        fixtures::PAYEE,
        fixtures::CREDITOR_ID,
        "48.00",
        "MANDAT-1",
        "2025-03-01",
        "<ReqdColltnDt>2026-01-09</ReqdColltnDt>",
        "<Cd>CORE</Cd>",
        "<SeqTp>RCUR</SeqTp>",
        "BEITRAG-1",
        "Beitrag 2027",
    ] {
        assert!(document.contains(field), "{field} missing in {document}");
    }
}

fn the_receipt_carries_the_banks_order_id<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);

    let step = flow::debit(&mut bank, &account, &collection(), &fee()).unwrap();
    let receipt = finish(&mut bank, step).unwrap();

    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some(mock.ledger().executed()[0].order_id()));
}

fn a_b2b_collection_is_submitted_as_a_b2b_debit<F: Flavour>() {
    // [Messages C.10.2.6.2.2] HKBSE, local instrument B2B.
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);

    let step = flow::debit(&mut bank, &account, &collection().b2b(), &fee()).unwrap();
    finish(&mut bank, step).unwrap();

    assert!(executed_document(&mock, Transaction::B2bDirectDebit).contains("<Cd>B2B</Cd>"));
}

fn the_sequence_type_is_written_as_asked<F: Flavour>() {
    // DFÜ agreement, appendix 3, 2.2.2.5 SeqTp.
    assert_eq!(collection().sequence(), SequenceType::Recurring);
    for (collection, code) in
        [(collection().first(), "FRST"), (collection().last(), "FNAL"), (collection().one_off(), "OOFF")]
    {
        let (mock, mut bank) = logged_in::<F>(creditor_bank());
        let account = flow::first_account(&mut bank);
        let step = flow::debit(&mut bank, &account, &collection, &fee()).unwrap();
        finish(&mut bank, step).unwrap();
        let document = executed_document(&mock, Transaction::DirectDebit);
        assert!(document.contains(&format!("<SeqTp>{code}</SeqTp>")), "{code}: {document}");
    }
}

fn several_debits_become_one_batch_with_their_sum<F: Flavour>() {
    // [Messages C.10.3.2.2.2] HKDME: one document, every debit, the sum
    // (CtrlSum "muss … befüllt sein").
    let (mock, mut bank) = logged_in::<F>(creditor_bank().debit_control_sum_required(true));
    let account = flow::first_account(&mut bank);
    let second = DirectDebit::new(
        "Erika Mustermann",
        fixtures::iban(fixtures::SECOND_IBAN),
        fixtures::euros(24_00),
        "MANDAT-2",
        signed(),
    );

    let step = flow::debits(&mut bank, &account, &collection(), &[fee(), second]).unwrap();
    finish(&mut bank, step).unwrap();

    let document = executed_document(&mock, Transaction::BatchDirectDebit);
    assert_eq!(document.matches("<DrctDbtTxInf>").count(), 2, "{document}");
    assert!(document.contains("<CtrlSum>72.00</CtrlSum>"), "{document}");
}

fn an_empty_batch_is_refused_before_anything_is_sent<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let result = flow::debits(&mut bank, &account, &collection(), &[]);

    assert!(matches!(&result, Err(Error::Field(field)) if field.field() == Field::Transactions), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn the_newest_debit_schema_both_sides_know_is_written<F: Flavour>() {
    // [Messages C.10.2.5.4.2] the schema of HISPAS, in the bank's spelling.
    let schemas = vec![
        fixtures::pain_001(),
        SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.008.001.02").unwrap(),
        fixtures::pain_008(),
    ];
    let (mock, mut bank) = logged_in::<F>(creditor_bank().sepa_descriptors(schemas));
    let account = flow::first_account(&mut bank);

    let step = flow::debit(&mut bank, &account, &collection(), &fee()).unwrap();
    finish(&mut bank, step).unwrap();

    assert!(executed_document(&mock, Transaction::DirectDebit).contains("pain.008.001.08"));
}

fn a_bank_without_a_debit_schema_gets_nothing<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(creditor_bank().sepa_descriptors(vec![fixtures::pain_001()]));
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let result = flow::debit(&mut bank, &account, &collection(), &fee());

    assert!(matches!(result, Err(Error::NotOffered(NotOffered::NotAllowed { .. }))), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn an_invalid_creditor_identifier_is_refused_before_anything_is_sent<F: Flavour>() {
    // DFÜ agreement, appendix 3, 2.2.2 "Creditor Identifier": check digits
    // MOD 97-10.
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let wrong = DebitCollection::new("DE97ZZZ09999999999", fixtures::date(1, 9));

    let result = flow::debit(&mut bank, &account, &wrong, &fee());

    let Err(Error::Field(field)) = &result else { panic!("{result:?}") };
    assert_eq!(field.field(), Field::CreditorId);
    assert!(matches!(field.problem(), FieldProblem::Invalid(value) if value.kind() == "creditor identifier"));
    assert_eq!(messages(&mock), sent);
}

fn a_mandate_reference_against_the_rules_is_refused_naming_it<F: Flavour>() {
    // DFÜ agreement, appendix 3, 2.2.2.6 MndtId: SEPA characters, no "/" at
    // the start.
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let wrong =
        DirectDebit::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(100), "/M-1", signed());

    let result = flow::debit(&mut bank, &account, &collection(), &wrong);

    assert!(matches!(&result, Err(Error::Field(field)) if field.field() == Field::MandateId), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn an_amount_beyond_whole_cents_is_refused_before_anything_is_sent<F: Flavour>() {
    // DFÜ agreement, appendix 3, 2.2.2.6 InstdAmt: euro with at most two
    // decimal places; the amount is never rounded on the way.
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let amount = Amount { value: Decimal::new(48_005, 3).unwrap(), currency: Currency::EUR };
    let debit = DirectDebit::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), amount, "M-1", signed());

    let result = flow::debit(&mut bank, &account, &collection(), &debit);

    assert!(matches!(result, Err(Error::Document(WriteError::Amount))), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn the_purpose_is_converted_and_the_name_kept<F: Flavour>() {
    // By design (ARCHITECTURE §16.1): the purpose in the basic SEPA set
    // by default, shown before submitting; names in the DK set as written.
    let debit =
        DirectDebit::new("Jörg Müller", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(100), "M-1", signed())
            .purpose("Beitrag für März & April");
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_debit(&account, &collection(), &debit).unwrap();
    assert_eq!(order.summary().payments()[0].purpose(), Some("Beitrag fuer Maerz + April"));
    assert_eq!(order.conversions().len(), 1, "the purpose, listed");
    let kept = bank.prepare_debit(&account, &collection(), &debit.clone().keep_purpose()).unwrap();
    assert_eq!(kept.summary().payments()[0].purpose(), Some("Beitrag für März & April"));

    let step = flow::debit(&mut bank, &account, &collection(), &debit).unwrap();
    finish(&mut bank, step).unwrap();

    let document = executed_document(&mock, Transaction::DirectDebit);
    assert!(document.contains("<Nm>Jörg Müller</Nm>"), "{document}");
    assert!(document.contains("<Ustrd>Beitrag fuer Maerz + April</Ustrd>"), "{document}");
}

fn a_name_outside_the_german_set_is_refused<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    let debit =
        DirectDebit::new("Café Muster", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(100), "M-1", signed());

    let result = flow::debit(&mut bank, &account, &collection(), &debit);

    assert!(matches!(&result, Err(Error::Field(field)) if field.field() == Field::DebtorName), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn a_debit_the_bank_does_not_offer_passes_through_with_the_dialog_open<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(creditor_bank().not_offered(Transaction::DirectDebit));
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);

    let error = flow::debit(&mut bank, &account, &collection(), &fee()).unwrap_err();

    let expected = Transaction::DirectDebit.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::Transaction { segment }) if *segment == expected),
        "{error:?}"
    );
    assert_eq!(messages(&mock), sent);
    assert!(bank.is_logged_in());
}

fn the_reference_of_the_collection_names_the_order_in_doubt<F: Flavour>() {
    // The application's reference travels with the order (never sent) and
    // names it in every challenge.
    let (_mock, mut bank) = logged_in::<F>(creditor_bank());
    let account = flow::first_account(&mut bank);
    let reference = OrderRef::new("collection-42").unwrap();

    let step = flow::debit(&mut bank, &account, &collection().reference(reference.clone()), &fee()).unwrap();

    let challenge = flow::challenge(Ok::<_, Error>(step));
    assert_eq!(challenge.reference(), Some(&reference));
}

fn a_collection_in_doubt_is_recorded_under_its_reference<F: Flavour>() {
    // ARCHITECTURE §11.1, GUIDE "An order in doubt": the answer to the TAN
    // is lost, the bank may have accepted the debit; the store keeps it
    // under the collection's reference, so it is not submitted twice.
    let lost = Fault::ConnectionLost(Delivery::Unknown);
    let mock = MockBank::new(creditor_bank().fault(At::Authorisation, lost));
    let mut bank = F::stored(&mock, prepared(&mock), MemoryStore::new()).unwrap();
    login(&mut bank);
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let reference = OrderRef::new("collection-43").unwrap();
    let collection = collection().reference(reference.clone());
    let challenge = tan(flow::debit(&mut bank, &account, &collection, &fee()));

    let error = bank.resume(&credentials, challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    let references: Vec<_> = bank.orders_in_doubt().iter().map(|intent| intent.reference().cloned()).collect();
    assert_eq!(references, [Some(reference)]);
}
