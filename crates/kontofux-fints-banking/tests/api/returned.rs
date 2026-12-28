//! Returning a direct debit through the facade: listed, shown with the
//! bank's price, submitted and recorded like every order; one the bank
//! cannot identify is refused by field when it is prepared.

use kontofux_fints_banking::ops::ReturnDirectDebit;
use kontofux_fints_banking::{
    AccountRef, Bic, Error, Field, FieldProblem, OrderFate, OrderKind, Period, PreparedOrder, ReturnReason,
    ReturnableDebit, SegmentId, Time,
};
use kontofux_fints_testkit::bank::{At, Fault, MockReturnableDebit, Reshape, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, finish, logged_in, messages};
use crate::support::{Facade, Flavour};

both_facades!(
    a_listed_debit_is_shown_submitted_and_recorded,
    a_kept_return_reads_back_as_shown,
    a_debit_the_bank_cannot_identify_is_refused_by_field,
    a_debit_listed_as_returned_is_not_returned_again,
    a_lost_answer_is_in_doubt,
    a_debit_listed_without_the_users_bic_is_returned_with_the_one_known,
);

fn mock_debit() -> MockReturnableDebit {
    let (own, creditor) = (fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::PAYEE_IBAN));
    let (day, amount) = (fixtures::date(1, 2), fixtures::euros(4_990));
    MockReturnableDebit::new(own, "D-1", day, amount, "Sportverein Muster", creditor)
        .references("E2E-1", "MANDAT-7", fixtures::CREDITOR_ID)
        .purpose("Beitrag für Müller")
}

fn holding() -> Scenario {
    Scenario::new().returnable_debit(mock_debit()).debit_return_price(fixtures::euros(350))
}

fn listed<B: Facade>(bank: &mut B) -> ReturnableDebit {
    let account = flow::first_account(bank);
    let step = bank.returnable_debits(&fixtures::credentials(), &account, Period::all()).unwrap();
    finish(bank, step).unwrap().into_value().remove(0)
}

fn a_listed_debit_is_shown_submitted_and_recorded<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(holding());
    let debit = listed(&mut bank);

    let order = bank.prepare_debit_return(&debit, Some(ReturnReason::Disputed), Some(fixtures::order_ref(5))).unwrap();

    let summary = order.summary();
    assert_eq!((summary.kind(), summary.message_id()), (OrderKind::ReturnDirectDebit, ""));
    let shown = summary.debit_return().unwrap();
    assert_eq!((shown.debit(), shown.reason()), (&debit, Some(ReturnReason::Disputed)));
    assert_eq!(shown.price(), Some(fixtures::euros(350)));
    let back = &summary.payments()[0];
    assert_eq!((back.name(), back.amount()), ("Sportverein Muster", fixtures::euros(4_990)));
    assert_eq!(back.purpose(), Some("Beitrag für Müller"), "as booked, no document that would convert it");
    assert_eq!(summary.held_order_id().map(|id| id.as_str()), Some("D-1"));
    let debug = format!("{order:?}");
    assert!(!debug.contains("Sportverein") && !debug.contains("Beitrag"), "{debug}");

    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    let receipt = finish(&mut bank, step).unwrap();

    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("D-1"));
    assert_eq!(mock.ledger().executed()[0].transaction(), Transaction::ReturnDirectDebit);
    assert_eq!(bank.accepted_orders()[0].reference(), Some(&fixtures::order_ref(5)));
    assert!(listed(&mut bank).is_returned());
}

fn a_kept_return_reads_back_as_shown<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(holding().debit_return_needs_order_data(true));
    let creditor = |bic| AccountRef::sepa(fixtures::iban(fixtures::PAYEE_IBAN), bic);
    let account = flow::first_account(&mut bank);
    let complete = ReturnableDebit::new(&account, fixtures::date(1, 2), fixtures::euros(4_990))
        .with_booked_time(Time::new(9, 30, 0).unwrap())
        .with_creditor("Sportverein Muster", Some(creditor(Some(Bic::parse("TESTDEFF").unwrap()))))
        .with_transaction_code("NDDT+105")
        .with_mandate_id("MANDAT-7")
        .with_creditor_id(fixtures::CREDITOR_ID)
        .with_value_date(fixtures::date(1, 3));

    for debit in [listed(&mut bank), complete] {
        for reason in [None, Some(ReturnReason::NoMandate), Some(ReturnReason::Disputed)] {
            let order = bank.prepare_debit_return(&debit, reason, Some(fixtures::order_ref(6))).unwrap();
            let bytes = order.to_bytes();
            let read = PreparedOrder::<ReturnDirectDebit>::from_bytes(&bytes).unwrap();
            assert_eq!((read.summary(), read.order()), (order.summary(), order.order()));
            assert_eq!(read.to_bytes(), bytes);
            for position in 0..bytes.len() {
                let mut changed = bytes.clone();
                changed[position] ^= 0x04;
                assert!(PreparedOrder::<ReturnDirectDebit>::from_bytes(&changed).is_err(), "byte {position}");
            }
        }
    }
    let debit = listed(&mut bank);
    let kept = bank.prepare_debit_return(&debit, None, None).unwrap().to_bytes();
    let step = bank.submit(&fixtures::credentials(), PreparedOrder::<ReturnDirectDebit>::from_bytes(&kept).unwrap());
    finish(&mut bank, step.unwrap()).unwrap();
    assert_eq!(mock.ledger().executed().len(), 1);
}

fn a_debit_the_bank_cannot_identify_is_refused_by_field<F: Flavour>() {
    let bare = || ReturnableDebit::new(fixtures::account(), fixtures::date(1, 2), fixtures::euros(4_990));
    let creditor = || AccountRef::sepa(fixtures::iban(fixtures::PAYEE_IBAN), None);
    let named = |account| bare().with_creditor("Sportverein Muster", account);
    let cases = [
        (true, bare(), Field::CreditorName),
        (true, named(None), Field::CreditorIban),
        (true, named(Some(creditor())), Field::CreditorBic),
        (false, named(Some(creditor())), Field::DebitId),
    ];
    for (by_data, debit, field) in cases {
        let (mock, mut bank) = logged_in::<F>(holding().debit_return_needs_order_data(by_data));
        let sent = messages(&mock);
        let error = bank.prepare_debit_return(&debit, None, None).unwrap_err();
        let Error::Field(problem) = &error else { panic!("{error:?}") };
        assert_eq!((problem.field(), problem.problem()), (field, &FieldProblem::Missing));
        assert_eq!(messages(&mock), sent);
    }
}

fn a_debit_listed_as_returned_is_not_returned_again<F: Flavour>() {
    let returned = mock_debit().returned_on(fixtures::date(1, 2));
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().returnable_debit(returned));
    let debit = listed(&mut bank);
    assert_eq!((debit.is_returned(), debit.returned_on()), (true, Some(fixtures::date(1, 2))));

    let refused = bank.prepare_debit_return(&debit, None, None);

    assert!(matches!(refused, Err(Error::NotOffered(_))), "{refused:?}");
}

fn a_debit_listed_without_the_users_bic_is_returned_with_the_one_known<F: Flavour>() {
    // "Nationale Kontoverbindung erlaubt" = N: only IBAN and BIC name an
    // account, and the bank lists the debit without the BIC.
    let edit = Reshape::Bytes {
        segment: SegmentId::from_static("HIDSB"),
        find: format!("{}:TESTDEFFXXX", fixtures::IBAN).into_bytes(),
        replace: fixtures::IBAN.as_bytes().to_vec(),
    };
    let scenario = holding().national_accounts(false).reshape(At::Transaction(Transaction::ReturnableDebits), [edit]);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let step = bank.accounts(&fixtures::credentials()).unwrap();
    let account = finish(&mut bank, step).unwrap().into_value().remove(0);
    let step = bank.returnable_debits(&fixtures::credentials(), &account, Period::all()).unwrap();
    let debit = finish(&mut bank, step).unwrap().into_value().remove(0);
    assert_eq!(debit.account(), account.reference());

    let order = bank.prepare_debit_return(&debit, None, None).unwrap();
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    finish(&mut bank, step).unwrap();

    assert_eq!(mock.ledger().executed().len(), 1);
}

fn a_lost_answer_is_in_doubt<F: Flavour>() {
    let lost = Fault::ConnectionLost(kontofux_fints::transport::Delivery::Unknown);
    let transaction = Transaction::ReturnDirectDebit;
    let scenario = holding().sca(transaction, Sca::Exempt).fault(At::Transaction(transaction), lost);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let debit = listed(&mut bank);
    let order = bank.prepare_debit_return(&debit, None, None).unwrap();

    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

    assert_eq!(error.order_fate(), OrderFate::InDoubt, "{error:?}");
    assert_eq!((mock.ledger().submissions(transaction), bank.orders_in_doubt().len()), (1, 1));
}
