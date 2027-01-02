//! The account services: electronic statements as PDF documents, handed
//! over first and acknowledged afterwards ([Messages
//! C.2.5, C.9.4]), their overview, the PIN change, which hands back the
//! credentials to use from then on [PINTAN C.1.1, B.4.3.1.1], and the PIN
//! lock [PINTAN C.1.2].

use kontofux_fints::error::EncodeError;
use kontofux_fints::op::PayloadFormat;
use kontofux_fints_banking::Error;
use kontofux_fints_testkit::bank::{MockBank, MockElectronicStatement, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{done, first_account, logged_in, login, messages, ready, tan};
use crate::support::{Facade, Flavour, prepared};

both_facades!(
    new_statements_come_as_pdf_documents,
    statements_are_handed_over_before_they_are_acknowledged,
    statements_never_acknowledged_come_again,
    a_statement_left_at_the_bank_is_delivered_again_and_the_others_are_acknowledged,
    leaving_every_statement_at_the_bank_sends_nothing,
    an_acknowledgement_after_another_call_is_stale_and_sends_nothing,
    statements_without_a_required_acknowledgement_are_collected_across_pages,
    a_statement_that_needs_a_tan_is_continued_with_resume,
    statements_need_a_login,
    the_overview_lists_the_statements,
    a_pin_change_returns_the_new_credentials_and_ends_the_dialog,
    a_pin_change_without_a_login_runs_in_a_dialog_of_its_own,
    a_pin_change_confirmed_after_a_restart_is_executed,
    a_pin_outside_the_banks_limits_is_refused_before_sending,
    the_pin_is_locked_in_a_dialog_of_its_own,
    a_locked_pin_is_unlocked_with_a_tan_in_a_dialog_of_its_own,
    a_lock_is_lifted_only_while_logged_out,
    a_lock_from_an_open_dialog_sends_nothing_after_it,
    a_pin_change_or_lock_in_doubt_sends_nothing_after_it,
    a_bank_that_authenticates_the_dialog_of_its_own_is_asked_again_after_a_login,
);

fn statement(number: u32) -> MockElectronicStatement {
    MockElectronicStatement::new(fixtures::iban(fixtures::IBAN), number, fixtures::pdf_document(number))
}

fn numbers(documents: &kontofux_fints_banking::Documents) -> Vec<Option<u32>> {
    documents.statements().iter().map(|statement| statement.number()).collect()
}

fn new_statements_come_as_pdf_documents<F: Flavour>() {
    let scenario = Scenario::new()
        .pdf_base64(true)
        .electronic_statement(statement(10).fetched())
        .electronic_statement(statement(11).file_name("Auszug_11.pdf"));
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);

    let documents = done(bank.statement_documents(&fixtures::credentials(), &account)).into_value();

    let [statement] = documents.statements() else { panic!("one statement: {documents:?}") };
    assert_eq!(statement.format(), &PayloadFormat::Pdf);
    assert_eq!(statement.document().bytes(), fixtures::pdf_document(11));
    assert_eq!((statement.number(), statement.file_name()), (Some(11), Some("Auszug_11.pdf")));
    assert!(!documents.needs_acknowledgement() && !documents.has_more());
}

fn statements_are_handed_over_before_they_are_acknowledged<F: Flavour>() {
    // The old facade acknowledged page by page and dropped
    // everything when a later page failed.
    let scenario = Scenario::new()
        .statement_receipts(true)
        .electronic_statements_per_page(1)
        .electronic_statement(statement(11).receipt_code(b"QTG-11"))
        .electronic_statement(statement(12).receipt_code(b"QTG-12"));
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);
    let credentials = fixtures::credentials();

    let first = done(bank.statement_documents(&credentials, &account)).into_value();
    assert_eq!(numbers(&first), [Some(11)]);
    assert!(first.needs_acknowledgement() && first.has_more());
    assert!(mock.ledger().services().acknowledged().is_empty(), "nothing acknowledged before the hand-over");
    bank.acknowledge_documents(&credentials, &first).unwrap();
    let second = done(bank.statement_documents(&credentials, &account)).into_value();
    bank.acknowledge_documents(&credentials, &second).unwrap();

    assert_eq!(numbers(&second), [Some(12)]);
    let services = mock.ledger().services().clone();
    assert_eq!(services.acknowledged(), [Some(b"QTG-11".to_vec()), Some(b"QTG-12".to_vec())]);
    assert_eq!(services.refused_acknowledgements(), 0);
    assert!(bank.is_logged_in(), "the dialog stays open");
}

fn statements_never_acknowledged_come_again<F: Flavour>() {
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement(11));
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);
    let credentials = fixtures::credentials();
    done(bank.statement_documents(&credentials, &account));

    let again = done(bank.statement_documents(&credentials, &account)).into_value();

    assert_eq!(numbers(&again), [Some(11)], "the application lost nothing");
    assert!(mock.ledger().services().acknowledged().is_empty());
}

fn a_statement_left_at_the_bank_is_delivered_again_and_the_others_are_acknowledged<F: Flavour>() {
    let scenario = Scenario::new()
        .statement_receipts(true)
        .electronic_statement(statement(11).receipt_code(b"QTG-11"))
        .electronic_statement(statement(12).receipt_code(b"QTG-12"));
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);
    let credentials = fixtures::credentials();
    let mut documents = done(bank.statement_documents(&credentials, &account)).into_value();
    assert_eq!(numbers(&documents), [Some(11), Some(12)]);

    // The application could store the second only.
    documents.leave_at_bank(0);
    bank.acknowledge_documents(&credentials, &documents).unwrap();

    assert_eq!(mock.ledger().services().acknowledged(), [Some(b"QTG-12".to_vec())]);
    let again = done(bank.statement_documents(&credentials, &account)).into_value();
    assert_eq!(numbers(&again), [Some(11)], "the one left comes again");
}

fn leaving_every_statement_at_the_bank_sends_nothing<F: Flavour>() {
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement(11));
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);
    let credentials = fixtures::credentials();
    let mut documents = done(bank.statement_documents(&credentials, &account)).into_value();
    documents.leave_at_bank(0);
    documents.leave_at_bank(7);
    let sent = messages(&mock);

    bank.acknowledge_documents(&credentials, &documents).unwrap();

    assert_eq!(messages(&mock), sent);
    assert!(documents.needs_acknowledgement(), "the bank still wants it: it delivers the statement again");
}

fn an_acknowledgement_after_another_call_is_stale_and_sends_nothing<F: Flavour>() {
    // [Messages C.9.4]: the acknowledgement refers to the answer right
    // before it.
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement(11));
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);
    let credentials = fixtures::credentials();
    let documents = done(bank.statement_documents(&credentials, &account)).into_value();
    done(bank.accounts(&credentials));
    let sent = messages(&mock);

    let result = bank.acknowledge_documents(&credentials, &documents);

    assert!(matches!(result, Err(Error::Stale)), "{result:?}");
    assert_eq!(messages(&mock), sent);
}

fn statements_without_a_required_acknowledgement_are_collected_across_pages<F: Flavour>() {
    let scenario = Scenario::new()
        .electronic_statements_per_page(1)
        .electronic_statement(statement(11))
        .electronic_statement(statement(12));
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);
    let credentials = fixtures::credentials();

    let documents = done(bank.statement_documents(&credentials, &account)).into_value();
    bank.acknowledge_documents(&credentials, &documents).unwrap();

    assert_eq!(numbers(&documents), [Some(11), Some(12)]);
    assert!(mock.ledger().services().acknowledged().is_empty(), "nothing to acknowledge, nothing sent");
}

fn a_statement_that_needs_a_tan_is_continued_with_resume<F: Flavour>() {
    let scenario =
        Scenario::new().sca(Transaction::ElectronicStatementPdf, Sca::Required).electronic_statement(statement(11));
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);

    let challenge = tan(bank.statement_documents(&fixtures::credentials(), &account));
    let documents = done(bank.resume(&fixtures::credentials(), challenge.answer(fixtures::tan()))).into_value();

    assert_eq!(documents.statements().len(), 1);
}

fn statements_need_a_login<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().electronic_statement(statement(11)));
    let account = first_account(&mut bank);
    bank.logout(&fixtures::credentials()).unwrap();
    let before = messages(&mock);

    let result = bank.statement_documents(&fixtures::credentials(), &account);

    assert!(matches!(result, Err(Error::NotLoggedIn)), "{result:?}");
    assert_eq!(messages(&mock), before);
}

fn the_overview_lists_the_statements<F: Flavour>() {
    let scenario = Scenario::new().electronic_statement(statement(10).fetched()).electronic_statement(statement(11));
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let account = first_account(&mut bank);

    let overview = done(bank.statement_overview(&fixtures::credentials(), &account)).into_value();

    let listed: Vec<_> = overview.iter().map(|summary| summary.number()).collect();
    assert_eq!(listed, [Some(10), Some(11)]);
}

fn a_pin_change_returns_the_new_credentials_and_ends_the_dialog<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());

    let challenge = tan(bank.change_pin(&fixtures::credentials(), fixtures::new_pin()));
    let reply = done(bank.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())));
    let credentials = reply.into_value();

    assert!(!bank.is_logged_in(), "the dialog was ended");
    assert_eq!(mock.ledger().services().pin_changes(), 1);
    assert_eq!(mock.ledger().refused_pins(), 0);
    done(bank.login(&credentials));
    assert!(bank.is_logged_in(), "the returned credentials open a dialog");
}

fn a_pin_change_without_a_login_runs_in_a_dialog_of_its_own<F: Flavour>() {
    // [PINTAN B.4.3.1]: a PIN the bank wants changed before any login
    // (3916) is changed in a dialog of its own.
    let (mock, mut bank) = ready::<F>(Scenario::new().pin_change_required());
    let credentials = fixtures::credentials();

    let mut step = bank.change_pin(&credentials, fixtures::new_pin()).unwrap();
    while let kontofux_fints_banking::Step::Challenge(challenge) = step {
        step = bank.resume(&credentials, crate::support::flow::answer(challenge)).unwrap();
    }

    let kontofux_fints_banking::Step::Done(reply) = step else { panic!("done") };
    assert_eq!(mock.ledger().services().pin_changes(), 1);
    assert!(!bank.is_logged_in());
    done(bank.login(reply.value()));
}

fn a_pin_change_confirmed_after_a_restart_is_executed<F: Flavour>() {
    // [PINTAN C.1.1 b)] the bank's confirmation makes the new PIN the valid
    // one: an application that trusts `order_fate()` must store it, or every
    // later login counts towards the lock.
    use kontofux_fints::error::Remedy;
    use kontofux_fints::op::ChangePin;
    use kontofux_fints::outcome::OrderFate;
    use kontofux_fints::sca::Challenge;
    let mock = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut first = F::stored(&mock, prepared(&mock), store.clone()).unwrap();
    login(&mut first);
    drop(tan(first.change_pin(&fixtures::credentials(), fixtures::new_pin())));
    drop(first);
    let mut restarted = F::stored(&mock, prepared(&mock), store).unwrap();
    let pending = restarted.pending_challenge().expect("the challenge in the store");
    let Ok(Challenge::Tan(challenge)) = pending.downcast::<ChangePin>() else { panic!("a TAN challenge") };

    let error = restarted.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap_err();

    assert!(matches!(error, Error::PinChanged(_)), "{error:?}");
    assert_eq!(mock.ledger().services().pin_changes(), 1);
    assert_eq!(error.order_fate(), OrderFate::Executed);
    assert_eq!(error.remedy(), Remedy::UpdateLoginData);
}

fn a_pin_outside_the_banks_limits_is_refused_before_sending<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let before = messages(&mock);

    let result = bank.change_pin(&fixtures::credentials(), kontofux_fints::types::Pin::new("1234".to_owned()));

    assert!(matches!(&result, Err(Error::Other(_))), "{result:?}");
    // The documented cause, and the rule an application shows before.
    let source = result.as_ref().err().and_then(std::error::Error::source).expect("the cause");
    let Some(kontofux_fints::Error::Invalid(EncodeError::Invalid { field })) = source.downcast_ref() else {
        panic!("{source:?}")
    };
    assert_eq!(*field, "pin");
    assert_eq!(bank.capabilities().pin_length().min, Some(5));
    assert_eq!(result.err().map(|error| error.dialog()), Some(kontofux_fints_banking::DialogFate::Alive));
    assert_eq!(messages(&mock), before);
    assert!(bank.is_logged_in());
}

fn the_pin_is_locked_in_a_dialog_of_its_own<F: Flavour>() {
    let (mock, mut bank) = ready::<F>(Scenario::new());

    let mut step = bank.lock_pin(&fixtures::credentials()).unwrap();
    while let kontofux_fints_banking::Step::Challenge(challenge) = step {
        step = bank.resume(&fixtures::credentials(), crate::support::flow::answer(challenge)).unwrap();
    }

    assert_eq!(mock.ledger().services().pin_locks(), 1);
    assert!(!bank.is_logged_in());
}

fn a_lock_from_an_open_dialog_sends_nothing_after_it<F: Flavour>() {
    // [PINTAN C.2.2] the confirmation locks the PIN: a dialog end signed
    // with it is an attempt with a locked PIN.
    let (mock, mut bank) = logged_in::<F>(Scenario::new());

    let reply = done(bank.lock_pin(&fixtures::credentials()));
    let sent = messages(&mock);
    bank.logout(&fixtures::credentials()).expect("nothing to end");

    assert!(reply.diagnostics().is_empty(), "{:?}", reply.diagnostics());
    assert_eq!(mock.ledger().services().pin_locks(), 1);
    assert!(mock.ledger().messages().last().is_some_and(|message| message.contains("HKPSP")));
    assert_eq!(messages(&mock), sent, "there is no dialog to log out of");
    assert!(!bank.is_logged_in());
    assert_eq!(mock.ledger().refused_pins(), 0);
}

fn a_pin_change_or_lock_in_doubt_sends_nothing_after_it<F: Flavour>() {
    // [Formals B.7.5.2, C.1] a status that "nicht eindeutig bestimmbar ist",
    // or only that the dialog ended, in the open dialog and in one of its
    // own: the bank may have the new PIN.
    use kontofux_fints::error::Remedy;
    use kontofux_fints::outcome::OrderFate;
    use kontofux_fints_testkit::bank::{At, Fault};
    for (transaction, fault) in [
        (Transaction::ChangePin, Fault::WithoutOrderCodes),
        (Transaction::ChangePin, Fault::AbortedAfterProcessing),
        (Transaction::LockPin, Fault::WithoutOrderCodes),
        (Transaction::LockPin, Fault::AbortedAfterProcessing),
    ] {
        for open in [true, false] {
            let scenario = Scenario::new().sca(transaction, Sca::Exempt).fault(At::Transaction(transaction), fault);
            let (mock, mut bank) = if open { logged_in::<F>(scenario) } else { ready::<F>(scenario) };

            let credentials = fixtures::credentials();
            let error = match transaction {
                Transaction::ChangePin => bank.change_pin(&credentials, fixtures::new_pin()).unwrap_err(),
                _ => bank.lock_pin(&credentials).unwrap_err(),
            };

            let context = format!("{transaction:?}, {fault:?}, open dialog: {open}: {error:?}");
            assert_eq!(error.order_fate(), OrderFate::InDoubt, "{context}");
            assert_eq!(error.remedy(), Remedy::Settle, "{context}");
            assert_eq!(bank.orders_in_doubt().len(), 1, "{context}");
            assert!(!bank.is_logged_in(), "{context}");
            let ledger = mock.ledger();
            let last = ledger.messages().last().expect("a message");
            assert!(last.contains(transaction.segment().as_str()), "{context}: {:?}", last.segments());
            assert_eq!(ledger.refused_pins(), 0, "{context}");
        }
    }
}

fn a_bank_that_authenticates_the_dialog_of_its_own_is_asked_again_after_a_login<F: Flavour>() {
    // [PINTAN B.4.3.1] the promise of `change_pin` and `lock_pin`, logged
    // out: where the bank wants a TAN for the dialog itself, nothing was
    // ordered and nothing stays in the record, so an application may log in
    // and make the same call again.
    use kontofux_fints::outcome::OrderFate;
    use kontofux_fints_banking::NotOffered;
    let scenario = Scenario::new().login_sca(Sca::Required).management_dialogs_authenticated();
    let (mock, mut bank) = ready::<F>(scenario);
    let credentials = fixtures::credentials();

    let change = bank.change_pin(&credentials, fixtures::new_pin()).unwrap_err();
    let lock = bank.lock_pin(&credentials).unwrap_err();

    for (error, named) in [(change, "HKPAE"), (lock, "HKPSP")] {
        let Error::NotOffered(NotOffered::AuthenticationRequired { segment }) = &error else {
            panic!("{named}: {error:?}")
        };
        assert_eq!(segment.as_str(), named);
        assert_eq!(error.order_fate(), OrderFate::NotExecuted, "{named}");
        assert!(mock.ledger().sent(named).is_empty(), "{named} was not sent");
    }
    assert!(bank.orders_in_doubt().is_empty());
    assert!(bank.accepted_orders().is_empty());
    assert!(!bank.is_logged_in());

    login(&mut bank);
    let challenge = tan(bank.change_pin(&credentials, fixtures::new_pin()));
    let changed = done(bank.resume(&credentials, challenge.answer(fixtures::tan()))).into_value();
    assert_eq!(mock.ledger().services().pin_changes(), 1);
    assert_eq!(mock.ledger().refused_pins(), 0);
    let challenge = tan(bank.login(&changed));
    done(bank.resume(&changed, challenge.answer(fixtures::tan())));
    assert!(bank.is_logged_in());
}

fn a_locked_pin_is_unlocked_with_a_tan_in_a_dialog_of_its_own<F: Flavour>() {
    // [PINTAN C.2.3] the right PIN and a TAN, in a dialog that carries
    // nothing else.
    let (mock, mut bank) = ready::<F>(Scenario::new().pin_locked());
    let credentials = fixtures::credentials();
    assert!(matches!(bank.login(&credentials), Err(Error::AccessLocked(_))));

    let challenge = tan(bank.unlock_pin(&credentials));
    done(bank.resume(&credentials, challenge.answer(fixtures::tan())));

    assert!(!bank.is_logged_in(), "the dialog of its own is ended");
    let ledger = mock.ledger();
    assert_eq!(ledger.services().pin_unlocks(), 1);
    assert!(ledger.messages().last().is_some_and(|message| message.contains("HKEND")));
    done(bank.login(&credentials));
    assert!(bank.is_logged_in(), "the PIN works again");
}

fn a_lock_is_lifted_only_while_logged_out<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let before = messages(&mock);

    let result = bank.unlock_pin(&fixtures::credentials());

    assert!(matches!(result, Err(Error::Busy)), "{result:?}");
    assert_eq!(messages(&mock), before);
    assert!(bank.is_logged_in());
}
