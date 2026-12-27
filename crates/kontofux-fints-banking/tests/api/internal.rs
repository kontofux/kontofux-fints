//! Transfers to the accounts the bank keeps as recipients ("SEPA-Übertrag")
//! [Messages C.10.2.8.2] through the facade: a transfer goes out only if the
//! bank listed its recipient in the same dialog, whoever asked for the
//! list; it is prepared, shown, submitted and recorded like every order.

use kontofux_fints_banking::ops::InternalTransfer;
use kontofux_fints_banking::{
    Amount, Bic, Error, Field, FieldProblem, NotOffered, OrderFate, OrderKind, PreparedOrder, RecipientAccount, Step,
    Transfer,
};
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockRecipientAccount, Reshape, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, answer, done, finish, logged_in, login, messages};
use crate::support::{Facade, Flavour};

const LIST: Transaction = Transaction::RecipientAccounts;
const TRANSFER: Transaction = Transaction::InternalTransfer;

fn recipient(iban: &str) -> MockRecipientAccount {
    MockRecipientAccount::new(fixtures::iban(fixtures::IBAN), fixtures::iban(iban), fixtures::HOLDER)
}

/// A bank that keeps the user's second account as recipient and needs no
/// TAN for transfers to it.
fn keeping() -> Scenario {
    Scenario::new().recipient_account(recipient(fixtures::SECOND_IBAN)).sca(TRANSFER, Sca::NotRequired)
}

fn to(iban: &str) -> Transfer {
    Transfer::new(fixtures::HOLDER, fixtures::iban(iban), fixtures::euros(20_000)).reference(fixtures::order_ref(1))
}

/// The transfer to the user's second account, prepared.
fn prepared<B: Facade>(bank: &mut B) -> PreparedOrder<InternalTransfer> {
    let account = flow::first_account(bank);
    bank.prepare_internal_transfer(&account, &to(fixtures::SECOND_IBAN)).unwrap()
}

fn listed<B: Facade>(bank: &mut B) -> Vec<RecipientAccount> {
    let account = flow::first_account(bank);
    let step = bank.recipient_accounts(&fixtures::credentials(), &account).unwrap();
    finish(bank, step).unwrap().into_value()
}

fn sent(mock: &MockBank) -> (u32, u32, usize) {
    let ledger = mock.ledger();
    (ledger.submissions(LIST), ledger.submissions(TRANSFER), ledger.executed().len())
}

both_facades!(
    a_transfer_to_a_listed_account_is_shown_and_sent_as_shown,
    without_a_list_of_this_dialog_the_submission_reads_it_first,
    the_list_is_read_anew_in_the_next_dialog,
    an_account_the_bank_no_longer_lists_gets_no_transfer,
    another_bic_than_the_listed_one_is_refused,
    a_list_over_several_pages_is_followed,
    a_list_that_needs_a_tan_is_the_applications_to_read,
    a_list_demanded_with_a_tan_against_hipins_is_reported_alike,
    a_readable_recipient_of_an_incomplete_list_is_paid_after_one_tan,
    a_payee_missing_from_an_incomplete_list_may_be_the_unreadable_one,
    the_last_list_read_in_a_dialog_decides,
    a_failed_list_moves_no_money,
    a_lost_answer_is_in_doubt_and_not_sent_again,
    a_transfer_with_a_tan_is_answered_like_every_order,
    what_the_bank_does_not_offer_is_refused_when_prepared,
    the_account_itself_is_no_recipient,
    a_kept_transfer_is_submitted_by_another_process,
);

fn a_transfer_to_a_listed_account_is_shown_and_sent_as_shown<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(keeping());
    let account = flow::first_account(&mut bank);
    let savings = listed(&mut bank).remove(0);
    let transfer = Transfer::to_recipient(&savings, fixtures::euros(20_000)).unwrap().purpose("Rücklage");

    let order = bank.prepare_internal_transfer(&account, &transfer).unwrap();

    let summary = order.summary();
    assert_eq!(
        (summary.kind(), summary.instant(), summary.execution_date()),
        (OrderKind::InternalTransfer, false, None)
    );
    let payment = &summary.payments()[0];
    assert_eq!((payment.name(), payment.iban().as_str()), (fixtures::HOLDER, fixtures::SECOND_IBAN));
    assert_eq!((payment.bic().map(|bic| bic.as_str()), payment.purpose()), (Some("TESTDEFFXXX"), Some("Ruecklage")));
    let document = String::from_utf8(order.order().document().xml().to_vec()).unwrap();
    assert!(document.contains("<Dt>1999-01-01</Dt>"), "no execution date: {document}");

    let receipt = done(bank.submit(&fixtures::credentials(), order));

    assert_eq!(sent(&mock), (1, 1, 1), "the list of the dialog is not read twice");
    assert_eq!(mock.ledger().executed()[0].document(), document.as_bytes());
    let id = receipt.intent().expect("recorded");
    assert_eq!(bank.accepted_orders().len(), 1);
    assert!(bank.acknowledge(id).unwrap() && bank.accepted_orders().is_empty());
}

fn without_a_list_of_this_dialog_the_submission_reads_it_first<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(keeping());
    let order = prepared(&mut bank);
    assert_eq!(sent(&mock), (0, 0, 0), "preparing sends nothing");

    done(bank.submit(&fixtures::credentials(), order));

    assert_eq!(sent(&mock), (1, 1, 1));
    let order: Vec<_> = mock.ledger().messages().iter().rev().take(2).map(|m| m.contains("HKCUM")).collect();
    assert_eq!(order, [true, false], "the list before the transfer");
}

fn the_list_is_read_anew_in_the_next_dialog<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(keeping());
    listed(&mut bank);
    let order = prepared(&mut bank);
    bank.logout(&fixtures::credentials()).unwrap();
    login(&mut bank);

    done(bank.submit(&fixtures::credentials(), order));

    assert_eq!(sent(&mock), (2, 1, 1));
}

fn an_account_the_bank_no_longer_lists_gets_no_transfer<F: Flavour>() {
    // With the list of the dialog and without one: refused before the
    // transfer is sent.
    for read_before in [true, false] {
        let (mock, mut bank) = logged_in::<F>(keeping());
        let account = flow::first_account(&mut bank);
        if read_before {
            listed(&mut bank);
        }
        let order = bank.prepare_internal_transfer(&account, &to(fixtures::PAYEE_IBAN)).unwrap();

        let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

        let Error::Field(problem) = &error else { panic!("{error:?}") };
        assert_eq!((problem.field(), problem.problem()), (Field::PayeeIban, &FieldProblem::NotListed));
        assert_eq!(error.order_fate(), OrderFate::NotExecuted);
        assert_eq!(sent(&mock), (1, 0, 0));
        assert!(bank.is_logged_in() && bank.orders_in_doubt().is_empty());
    }
}

fn another_bic_than_the_listed_one_is_refused<F: Flavour>() {
    // "Es dürfen nur IBAN und BIC … eingestellt werden, die den Werten für
    // Empfängerkonten entsprechen."
    let (mock, mut bank) = logged_in::<F>(keeping());
    let account = flow::first_account(&mut bank);
    let bic = |bic| to(fixtures::SECOND_IBAN).bic(Bic::parse(bic).unwrap());

    let order = bank.prepare_internal_transfer(&account, &bic("OTHEDEFFXXX")).unwrap();
    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();
    assert!(matches!(&error, Error::Field(problem) if problem.field() == Field::PayeeBic), "{error:?}");
    assert_eq!(sent(&mock).1, 0);

    let order = bank.prepare_internal_transfer(&account, &bic("TESTDEFF")).unwrap();
    done(bank.submit(&fixtures::credentials(), order));
    assert_eq!(sent(&mock).2, 1, "the primary office with and without XXX is the same");
}

fn a_list_over_several_pages_is_followed<F: Flavour>() {
    let scenario = Scenario::new()
        .recipient_account(recipient(fixtures::PAYEE_IBAN))
        .recipient_account(recipient(fixtures::SECOND_IBAN))
        .entries_per_page(LIST, 1)
        .sca(TRANSFER, Sca::NotRequired);
    let (mock, mut bank) = logged_in::<F>(scenario);
    let order = prepared(&mut bank);

    done(bank.submit(&fixtures::credentials(), order));
    assert_eq!(sent(&mock), (2, 1, 1), "found on the second page");
    assert_eq!(listed(&mut bank).len(), 2);
}

fn a_list_that_needs_a_tan_is_the_applications_to_read<F: Flavour>() {
    // The only challenge of a submission is the order's: a list that may
    // need a TAN is refused there and read by the application.
    let (mock, mut bank) = logged_in::<F>(keeping().sca(LIST, Sca::Required));
    let bytes = prepared(&mut bank).to_bytes();
    let before = messages(&mock);
    let order = || PreparedOrder::<InternalTransfer>::from_bytes(&bytes).unwrap();

    let error = bank.submit(&fixtures::credentials(), order()).unwrap_err();
    assert!(matches!(&error, Error::NotOffered(NotOffered::AuthenticationRequired { .. })), "{error:?}");
    assert_eq!(messages(&mock), before, "nothing was sent");

    listed(&mut bank);
    done(bank.submit(&fixtures::credentials(), order()));
    assert_eq!(sent(&mock), (1, 1, 1));
}

fn a_list_demanded_with_a_tan_against_hipins_is_reported_alike<F: Flavour>() {
    // HIPINS exempts HKCUB, the bank answers 9075: the list inside the
    // submission is refused, the transfer never sent.
    let (mock, mut bank) = logged_in::<F>(keeping().sca(LIST, Sca::Required).hipins_without_tan(LIST));
    let bytes = prepared(&mut bank).to_bytes();
    let order = || PreparedOrder::<InternalTransfer>::from_bytes(&bytes).unwrap();

    let error = bank.submit(&fixtures::credentials(), order()).unwrap_err();

    let list = LIST.segment();
    assert!(
        matches!(&error, Error::NotOffered(NotOffered::AuthenticationRequired { segment }) if *segment == list),
        "{error:?}"
    );
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert_eq!(sent(&mock), (1, 0, 0));
    assert!(bank.is_logged_in());

    listed(&mut bank);
    done(bank.submit(&fixtures::credentials(), order()));
    assert_eq!(sent(&mock), (2, 1, 1));
}

/// Two recipients; the list the bank gives at `at` has the test payee's IBAN
/// spoiled.
fn spoiled(at: At) -> Scenario {
    let edit = Reshape::Bytes {
        segment: kontofux_fints::types::SegmentId::from_static("HICUB"),
        find: fixtures::PAYEE_IBAN.as_bytes().to_vec(),
        replace: b"DE84000000009876543211".to_vec(),
    };
    keeping().recipient_account(recipient(fixtures::PAYEE_IBAN)).reshape(at, [edit])
}

/// Reads the list, answering its challenges; what was read of an
/// incomplete one.
fn read_incomplete<B: Facade>(bank: &mut B) -> (Vec<RecipientAccount>, usize) {
    let account = flow::first_account(bank);
    let (mut step, mut challenges) = (bank.recipient_accounts(&fixtures::credentials(), &account), 0);
    loop {
        match step {
            Ok(Step::Challenge(challenge)) => {
                challenges += 1;
                step = bank.resume(&fixtures::credentials(), answer(challenge));
            }
            Err(Error::Incomplete(incomplete)) => {
                let partial = incomplete.into_partial::<Vec<RecipientAccount>>().unwrap();
                return (partial.into_value(), challenges);
            }
            other => panic!("expected an incomplete list, got {other:?}"),
        }
    }
}

fn a_readable_recipient_of_an_incomplete_list_is_paid_after_one_tan<F: Flavour>() {
    // The list needs a TAN and one entry cannot be read: what was read is
    // kept, or the user would be asked for a TAN again and again.
    let (mock, mut bank) = logged_in::<F>(spoiled(At::Authorisation).sca(LIST, Sca::Required));
    let (recipients, challenges) = read_incomplete(&mut bank);
    assert_eq!((recipients.len(), challenges), (1, 1));

    let order = prepared(&mut bank);
    done(bank.submit(&fixtures::credentials(), order));

    assert_eq!(sent(&mock), (1, 1, 1));
}

fn a_payee_missing_from_an_incomplete_list_may_be_the_unreadable_one<F: Flavour>() {
    // Whoever read the list: the error does not claim that the bank does
    // not list the account.
    for read_before in [true, false] {
        let (mock, mut bank) = logged_in::<F>(spoiled(At::Transaction(LIST)));
        let account = flow::first_account(&mut bank);
        if read_before {
            read_incomplete(&mut bank);
        }
        let order = bank.prepare_internal_transfer(&account, &to(fixtures::PAYEE_IBAN)).unwrap();

        let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

        let Error::Field(problem) = &error else { panic!("{error:?}") };
        assert_eq!((problem.field(), problem.problem()), (Field::PayeeIban, &FieldProblem::ListIncomplete));
        assert_eq!(sent(&mock), (1, 0, 0));
    }
    // The readable one is found in a list the submission reads itself, too.
    let (mock, mut bank) = logged_in::<F>(spoiled(At::Transaction(LIST)));
    let order = prepared(&mut bank);
    done(bank.submit(&fixtures::credentials(), order));
    assert_eq!(sent(&mock), (1, 1, 1));
}

fn the_last_list_read_in_a_dialog_decides<F: Flavour>() {
    // The first list lacks the payee (its entry is spoiled), the second has
    // it. A second read that fails leaves no older list either.
    let (mock, mut bank) = logged_in::<F>(spoiled(At::Transaction(LIST)));
    let account = flow::first_account(&mut bank);
    read_incomplete(&mut bank);
    assert_eq!(listed(&mut bank).len(), 2);
    let order = bank.prepare_internal_transfer(&account, &to(fixtures::PAYEE_IBAN)).unwrap();
    done(bank.submit(&fixtures::credentials(), order));
    assert_eq!(sent(&mock), (2, 1, 1));

    // The account named once with its BIC and once without it, as the user
    // parameters have it, is the same one: the older list does not stay
    // beside the newer.
    let (mock, mut bank) = logged_in::<F>(spoiled(At::Transaction(LIST)));
    let bare = bank.known_accounts()[0].clone();
    assert_eq!((bare.reference().iban(), bare.reference().bic()), (account.reference().iban(), None));
    assert!(account.reference().bic().is_some());
    read_incomplete(&mut bank);
    done(bank.recipient_accounts(&fixtures::credentials(), &bare));
    let order = bank.prepare_internal_transfer(&account, &to(fixtures::PAYEE_IBAN)).unwrap();
    done(bank.submit(&fixtures::credentials(), order));
    assert_eq!(sent(&mock), (2, 1, 1));

    let omitted = [Reshape::Omit(kontofux_fints::types::SegmentId::from_static("HICUB"))];
    // The second list is found by the number of its message.
    let (probe, mut bank) = logged_in::<F>(keeping());
    let account = flow::first_account(&mut bank);
    done(bank.recipient_accounts(&fixtures::credentials(), &account));
    let second = u32::try_from(messages(&probe)).unwrap() + 1;
    let (mock, mut bank) = logged_in::<F>(keeping().reshape(At::Message(second), omitted));
    let account = flow::first_account(&mut bank);
    done(bank.recipient_accounts(&fixtures::credentials(), &account));
    bank.recipient_accounts(&fixtures::credentials(), &account).unwrap_err();
    if !bank.is_logged_in() {
        login(&mut bank);
    }
    let order = bank.prepare_internal_transfer(&account, &to(fixtures::SECOND_IBAN)).unwrap();
    done(bank.submit(&fixtures::credentials(), order));
    assert_eq!(sent(&mock), (3, 1, 1), "read anew for the transfer");
}

fn a_failed_list_moves_no_money<F: Flavour>() {
    let lost = Fault::ConnectionLost(kontofux_fints::transport::Delivery::Unknown);
    let (mock, mut bank) = logged_in::<F>(keeping().fault(At::Transaction(LIST), lost));
    let order = prepared(&mut bank);

    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

    assert_eq!(error.order_fate(), OrderFate::NotExecuted, "{error:?}");
    assert_eq!(sent(&mock), (1, 0, 0));
    assert!(bank.orders_in_doubt().is_empty());
}

fn a_lost_answer_is_in_doubt_and_not_sent_again<F: Flavour>() {
    let lost = Fault::ConnectionLost(kontofux_fints::transport::Delivery::Unknown);
    let (mock, mut bank) = logged_in::<F>(keeping().fault(At::Transaction(TRANSFER), lost));
    let order = prepared(&mut bank);

    let error = bank.submit(&fixtures::credentials(), order).unwrap_err();

    assert_eq!(error.order_fate(), OrderFate::InDoubt, "{error:?}");
    assert_eq!(sent(&mock), (1, 1, 1), "sent and executed once");
    assert_eq!(bank.orders_in_doubt()[0].reference(), Some(&fixtures::order_ref(1)));
}

fn a_transfer_with_a_tan_is_answered_like_every_order<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(keeping().sca(TRANSFER, Sca::Required));
    let order = prepared(&mut bank);

    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    assert!(matches!(step, Step::Challenge(_)));
    assert_eq!(mock.ledger().executed().len(), 0);
    finish(&mut bank, step).unwrap();

    assert_eq!(sent(&mock), (1, 1, 1));
}

fn what_the_bank_does_not_offer_is_refused_when_prepared<F: Flavour>() {
    for missing in [LIST, TRANSFER] {
        let (mock, mut bank) = logged_in::<F>(keeping().not_offered(missing));
        let account = flow::first_account(&mut bank);
        let before = messages(&mock);

        let refused = bank.prepare_internal_transfer(&account, &to(fixtures::SECOND_IBAN));

        assert!(matches!(refused, Err(Error::NotOffered(_))), "{refused:?}");
        assert_eq!(messages(&mock), before);
    }
}

fn the_account_itself_is_no_recipient<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(keeping());
    let account = flow::first_account(&mut bank);

    let refused = bank.prepare_internal_transfer(&account, &to(fixtures::IBAN)).unwrap_err();

    let Error::Field(problem) = refused else { panic!("{refused:?}") };
    assert_eq!((problem.field(), problem.problem()), (Field::PayeeIban, &FieldProblem::NotAllowed));
}

fn a_kept_transfer_is_submitted_by_another_process<F: Flavour>() {
    // Prepared in one process, authorised in a second, answered in a third:
    // the record and the bytes are all they share.
    let mock = MockBank::new(keeping().sca(TRANSFER, Sca::Required).continue_across_dialogs(true));
    let state = crate::support::prepared(&mock);
    let mut first = F::bank(&mock, state.clone());
    login(&mut first);
    let bytes = prepared(&mut first).to_bytes();
    drop(first);

    let store = MemoryStore::new();
    let mut second = F::stored(&mock, state.clone(), store.clone()).unwrap();
    login(&mut second);
    let order = PreparedOrder::<InternalTransfer>::from_bytes(&bytes).unwrap();
    let challenge = flow::challenge(second.submit(&fixtures::credentials(), order));
    let waiting = challenge.to_bytes();
    drop((challenge, second));

    let mut third = F::stored(&mock, state, store).unwrap();
    let kept = third.pending_challenge().expect("the record holds the challenge").as_bytes().to_vec();
    assert_eq!(kept, waiting);
    let challenge = kontofux_fints_banking::Challenge::<InternalTransfer>::from_bytes(&kept).unwrap();
    done(third.resume(&fixtures::credentials(), answer(challenge)));

    assert_eq!(mock.ledger().executed().len(), 1);
    assert_eq!(third.accepted_orders()[0].reference(), Some(&fixtures::order_ref(1)));
}

fn listed_as(recipient: MockRecipientAccount) -> RecipientAccount {
    let (_mock, mut bank) = logged_in::<crate::support::Blocking>(Scenario::new().recipient_account(recipient));
    listed(&mut bank).remove(0)
}

fn payee_name(recipient: MockRecipientAccount) -> Result<String, Error> {
    let scenario = Scenario::new().recipient_account(recipient.clone());
    let (_mock, mut bank) = logged_in::<crate::support::Blocking>(scenario);
    let account = flow::first_account(&mut bank);
    let transfer = Transfer::to_recipient(&listed_as(recipient), Amount::eur("1").unwrap()).unwrap();
    let order = bank.prepare_internal_transfer(&account, &transfer)?;
    Ok(order.summary().payments()[0].name().to_owned())
}

#[test]
fn both_parts_of_a_recipients_name_are_joined() {
    let two = recipient(fixtures::SECOND_IBAN).second_name("Max Mustermann");
    assert_eq!(payee_name(two).unwrap(), "Erika Mustermann Max Mustermann");
    // A first part of 35 characters is cut wherever it was full.
    let cut = MockRecipientAccount::new(
        fixtures::iban(fixtures::IBAN),
        fixtures::iban(fixtures::SECOND_IBAN),
        "Wohnungseigentuemergemeinschaft Mus",
    );
    let whole = payee_name(cut.second_name("terstrasse 1")).unwrap();
    assert_eq!(whole, "Wohnungseigentuemergemeinschaft Musterstrasse 1");
}

#[test]
fn a_name_outside_the_character_set_is_converted_visibly_and_a_missing_one_named() {
    let accented =
        MockRecipientAccount::new(fixtures::iban(fixtures::IBAN), fixtures::iban(fixtures::SECOND_IBAN), "René Müller");
    assert_eq!(payee_name(accented).unwrap(), "Rene Mueller", "the bank's own spelling, not the user's to correct");
    let error = payee_name(recipient(fixtures::SECOND_IBAN).unnamed()).unwrap_err();
    let Error::Field(problem) = error else { panic!("{error:?}") };
    assert_eq!((problem.field(), problem.problem()), (Field::PayeeName, &FieldProblem::Missing));
}
