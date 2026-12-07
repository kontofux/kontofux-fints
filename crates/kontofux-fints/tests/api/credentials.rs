//! A refused PIN is a typed error that the library never answers with
//! another attempt: each attempt with a wrong PIN counts towards the bank's
//! lock [Codes B.4 9942, 9930, 9931] (ARCHITECTURE §15.2).

use kontofux_fints::Error;
use kontofux_fints::error::{DialogFate, DoubtReason, Remedy};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{At, MockBank, MockTanMethod, Reshape, Scenario, Target};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, decoupled, fresh, ready, tan, transfer};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_wrong_pin_at_login_is_a_credentials_error,
    a_wrong_pin_in_the_synchronisation_is_tried_once,
    a_wrong_pin_with_a_tan_is_not_given_again_in_a_new_dialog,
    a_wrong_pin_with_a_tan_is_reported_without_cross_dialog_steps_too,
    a_wrong_pin_with_a_status_request_keeps_the_order_in_doubt,
    a_wrong_pin_with_a_status_request_asks_for_the_pin,
    a_wrong_pin_in_the_new_dialog_of_a_status_request_keeps_the_doubt_and_asks_for_the_pin,
    an_unreadable_or_new_login_data_answer_in_the_new_dialog_surfaces_as_itself,
    a_refused_signature_for_the_message_is_a_wrong_pin,
    a_wrong_pin_for_hkidn_is_a_wrong_pin,
    a_signature_refused_with_9941_in_a_login_asks_for_the_pin,
    a_locked_pin_or_access_at_any_scope_is_a_locked_access,
    an_access_locked_for_now_stops_the_login,
    a_lock_warning_beside_an_executed_order_leaves_it_in_doubt,
    an_unreadable_answer_to_a_login_is_never_retried_without_the_user,
    a_refused_approval_of_a_login_is_no_wrong_pin,
    new_login_data_end_the_dialog_and_name_the_new_ids,
);

/// Asserts that `error` reports the wrong PIN with the bank's codes.
fn assert_wrong_pin(error: &Error) {
    let Error::WrongPin(refused) = error else { panic!("expected a wrong PIN, got {error:?}") };
    assert!(refused.feedback().contains(ReturnCode::PIN_INVALID));
    assert_eq!(error.remedy(), Remedy::AskForPin);
    assert_eq!(error.dialog(), DialogFate::Closed);
    assert!(!error.is_retryable());
}

/// A bank of `scenario` with a store, and an access set up from it and
/// logged in.
fn stored<F: Flavour>(scenario: Scenario) -> (MockBank, F::Access<MemoryStore>) {
    let bank = MockBank::new(scenario);
    let mut access = F::load(bank.setup(), &bank, MemoryStore::new()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);
    (bank, access)
}

fn a_wrong_pin_at_login_is_a_credentials_error<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);

    let error = access.open(&fixtures::wrong_credentials()).unwrap_err();

    assert_wrong_pin(&error);
    assert_eq!(bank.ledger().refused_pins(), 1);
}

fn a_wrong_pin_in_the_synchronisation_is_tried_once<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = fresh::<F>(&bank);

    let error = access.synchronize(&fixtures::wrong_credentials()).unwrap_err();

    assert_wrong_pin(&error);
    assert_eq!(bank.ledger().refused_pins(), 1);
}

/// The test transfer suspended by a TAN challenge in a session of a bank of
/// `scenario`; the answer with the wrong PIN is given with `resume`, which
/// is allowed to continue in a new dialog where the bank allows that.
fn answered_with_a_wrong_pin<F: Flavour>(scenario: Scenario) -> (MockBank, F::Access<MemoryStore>, Error) {
    let (bank, mut access) = stored::<F>(scenario);
    let challenge = tan(access.execute(&fixtures::credentials(), transfer(1)));
    let opened = bank.ledger().dialogs_opened();

    let error = access.resume(&fixtures::wrong_credentials(), challenge.answer(fixtures::tan())).unwrap_err();

    assert_eq!(bank.ledger().dialogs_opened(), opened, "no new dialog with the wrong PIN");
    (bank, access, error)
}

fn a_wrong_pin_with_a_tan_is_not_given_again_in_a_new_dialog<F: Flavour>() {
    // [PINTAN B.1] the steps of an order may cross dialogs, but a refused
    // PIN is not a dialog the bank forgot: retrying would be a second
    // failed attempt for one action of the user.
    let (bank, access, error) = answered_with_a_wrong_pin::<F>(Scenario::new().continue_across_dialogs(true));

    assert_wrong_pin(&error);
    assert_eq!(bank.ledger().refused_pins(), 1);
    assert!(access.orders_in_doubt().is_empty(), "the refused message authorised nothing");
    assert!(bank.ledger().executed().is_empty());
}

fn a_wrong_pin_with_a_tan_is_reported_without_cross_dialog_steps_too<F: Flavour>() {
    let (bank, access, error) = answered_with_a_wrong_pin::<F>(Scenario::new());

    assert_wrong_pin(&error);
    assert_eq!(bank.ledger().refused_pins(), 1);
    assert!(access.orders_in_doubt().is_empty());
}

fn a_wrong_pin_with_a_status_request_keeps_the_order_in_doubt<F: Flavour>() {
    // The approval is given on the other device [PINTAN B.4.2.2]: a refused
    // status request does not say that the order was not executed.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(100);
    let (bank, mut access) = stored::<F>(Scenario::new().tan_method(method));
    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));
    bank.approve();

    let error = access.resume(&fixtures::wrong_credentials(), challenge.poll()).unwrap_err();

    // docs/API.md §4.1: an order that may have been executed is in doubt,
    // whatever else went wrong; the refused PIN is the cause.
    let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
    assert_eq!(doubt.reason(), DoubtReason::StatusUnknown);
    assert!(matches!(doubt.cause(), Some(Error::WrongPin(_))), "{doubt:?}");
    assert_eq!(access.orders_in_doubt().len(), 1);
    assert!(access.pending_challenge().is_none(), "the dialog of the challenge is gone");
}

fn a_wrong_pin_with_a_status_request_asks_for_the_pin<F: Flavour>() {
    // The order is in doubt, and the PIN was refused. An
    // application keyed on the remedy must not use the cached PIN again.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(100);
    let (bank, mut access) = stored::<F>(Scenario::new().tan_method(method));
    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));
    bank.approve();

    let error = access.resume(&fixtures::wrong_credentials(), challenge.poll()).unwrap_err();

    assert_eq!(error.order_fate(), kontofux_fints::outcome::OrderFate::InDoubt);
    assert_eq!(error.remedy(), Remedy::AskForPin);
    let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
    assert!(matches!(doubt.credentials_refusal(), Some(Error::WrongPin(_))), "{doubt:?}");
}

fn a_wrong_pin_in_the_new_dialog_of_a_status_request_keeps_the_doubt_and_asks_for_the_pin<F: Flavour>() {
    // The status request finds the dialog gone (9800 alone),
    // so it is asked again in a new dialog [PINTAN B.1], whose login the
    // bank refuses for the PIN. The order stays in doubt (the user approved
    // it), and the refused PIN is reported.
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(100);
    let (bank, mut access) = stored::<F>(Scenario::new().tan_method(method).continue_across_dialogs(true));
    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));
    bank.approve();
    bank.expire_dialogs();

    let error = access.resume(&fixtures::wrong_credentials(), challenge.poll()).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
    let listed: Vec<_> = access.orders_in_doubt().iter().map(|intent| intent.id()).collect();
    assert_eq!(doubt.intent().into_iter().collect::<Vec<_>>(), listed, "the error names the order of the record");
    assert!(matches!(doubt.credentials_refusal(), Some(Error::WrongPin(_))), "{doubt:?}");
    assert_eq!(error.remedy(), Remedy::AskForPin);
    assert_eq!(bank.ledger().refused_pins(), 1, "the new login only");
}

fn an_unreadable_or_new_login_data_answer_in_the_new_dialog_surfaces_as_itself<F: Flavour>() {
    // The status request finds the dialog gone, so it is asked
    // again in a new dialog [PINTAN B.1]. An unreadable answer to that login
    // may have refused the PIN, and 3072 asks for new login data
    // [Codes C.6]: either is attached to the order in doubt, and its remedy
    // is the application's, never "settle" alone with the same PIN.
    use kontofux_fints_testkit::bank::Fault;
    let method = || MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(100);
    let scenario = || Scenario::new().tan_method(method()).continue_across_dialogs(true);
    // The new login is the second message after the order (the status
    // request, the login): counted on a twin of the session.
    let (twin, mut twin_access) = stored::<F>(scenario());
    drop(decoupled(twin_access.execute(&fixtures::credentials(), transfer(1))));
    let login = u32::try_from(flow::messages(&twin) + 2).unwrap();
    let new_login_data = Reshape::Add {
        to: Target::Message,
        code: ReturnCode::NEW_LOGIN_DATA,
        parameters: vec!["newuser".to_owned(), "newcustomer".to_owned()],
    };
    let cases = [
        (scenario().fault(At::Message(login), Fault::Garbage), Remedy::RetryWithUser),
        (scenario().reshape(At::Message(login), [new_login_data]), Remedy::UpdateLoginData),
    ];
    for (scenario, remedy) in cases {
        let (bank, mut access) = stored::<F>(scenario);
        let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));
        bank.approve();
        bank.expire_dialogs();

        let error = access.resume(&fixtures::credentials(), challenge.poll()).unwrap_err();

        let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
        assert!(doubt.credentials_refusal().is_some(), "{doubt:?}");
        assert_eq!(error.remedy(), remedy, "{error:?}");
        assert_eq!(access.orders_in_doubt().len(), 1);
    }
}

const HKIDN: SegmentId = SegmentId::from_static("HKIDN");

/// The login of an access that is set up, answered with `edits`; the error,
/// and the messages the bank received for the login and after it.
fn login_answered<F: Flavour>(edits: Vec<Reshape>) -> (MockBank, Error, usize) {
    let bank = MockBank::new(Scenario::new().reshape(At::Login, edits));
    let mut access = ready::<F>(&bank);
    let before = flow::messages(&bank);

    let error = access.open(&fixtures::credentials()).unwrap_err();

    let sent = flow::messages(&bank) - before;
    (bank, error, sent)
}

fn a_refused_signature_for_the_message_is_a_wrong_pin<F: Flavour>() {
    // [Codes B.4] 9340 "Signatur fehlerhaft", Bezug Nachricht: with PIN/TAN
    // the PIN is the signature (hbci4java, AqHBCI).
    let (_bank, error, sent) = login_answered::<F>(vec![Reshape::MessageCode(ReturnCode::SIGNATURE_INVALID)]);

    let Error::WrongPin(refusal) = &error else { panic!("expected a wrong PIN, got {error:?}") };
    assert_eq!(refusal.codes(), [ReturnCode::SIGNATURE_INVALID]);
    assert_eq!(error.remedy(), Remedy::AskForPin);
    assert_eq!(sent, 1, "nothing more is sent with the refused PIN");
}

fn a_wrong_pin_for_hkidn_is_a_wrong_pin<F: Flavour>() {
    // [Codes B.4] 9942 "PIN ungültig" referred to the identification.
    let edits = vec![
        Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
        Reshape::add(Target::Segment(HKIDN), ReturnCode::PIN_INVALID),
    ];
    let (_bank, error, sent) = login_answered::<F>(edits);

    assert_wrong_pin(&error);
    assert_eq!(sent, 1);
}

fn a_signature_refused_with_9941_in_a_login_asks_for_the_pin<F: Flavour>() {
    // [Codes B.4] 9941 "Signatur ungültig" in a login, which carries HKTAN
    // process 4 and no TAN: the PIN, wherever the bank puts the code (banks
    // misplace codes). Never "retry later" with the same PIN.
    let hktan = Target::Segment(SegmentId::from_static("HKTAN"));
    let cases = [
        vec![Reshape::MessageCode(ReturnCode::TAN_INVALID)],
        vec![Reshape::MessageCode(ReturnCode::PARTLY_FAULTY), Reshape::add(hktan, ReturnCode::TAN_INVALID)],
        vec![
            Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
            Reshape::add(Target::Segment(HKIDN), ReturnCode::TAN_INVALID),
        ],
    ];
    for edits in cases {
        let (_bank, error, sent) = login_answered::<F>(edits);
        let Error::WrongPin(refusal) = &error else { panic!("expected a wrong PIN, got {error:?}") };
        assert_eq!(refusal.codes(), [ReturnCode::TAN_INVALID]);
        assert_eq!(error.remedy(), Remedy::AskForPin);
        assert_eq!(sent, 1, "nothing more is sent with the refused PIN");
    }
}

fn a_locked_pin_or_access_at_any_scope_is_a_locked_access<F: Flavour>() {
    // [Codes B.4] 9930 "Ihre PIN ist gesperrt", 9931 "Teilnehmersperre".
    let cases = [
        vec![
            Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
            Reshape::add(Target::Segment(HKIDN), ReturnCode::PIN_LOCKED),
        ],
        vec![Reshape::MessageCode(ReturnCode::ACCESS_LOCKED)],
    ];
    for edits in cases {
        let (_bank, error, sent) = login_answered::<F>(edits);
        assert!(matches!(error, Error::AccessLocked(_)), "{error:?}");
        assert_eq!(error.remedy(), Remedy::ContactBank);
        assert_eq!(sent, 1);
    }
}

fn an_access_locked_for_now_stops_the_login<F: Flavour>() {
    // [Codes B.3] 3938 "Ihr Zugang ist vorläufig gesperrt - bitte PIN-Sperre
    // aufheben": a warning, but every order would be refused; nothing more
    // is sent with the PIN, not even HKEND.
    let added = Reshape::add(Target::Message, ReturnCode::ACCESS_LOCKED_FOR_NOW);
    let (bank, error, sent) = login_answered::<F>(vec![added]);

    let Error::AccessLocked(refusal) = &error else { panic!("expected a locked access, got {error:?}") };
    assert_eq!(refusal.codes(), [ReturnCode::ACCESS_LOCKED_FOR_NOW]);
    assert_eq!(sent, 1);
    assert_eq!(bank.ledger().refused_pins(), 0, "the bank accepted the PIN itself");
}

fn a_lock_warning_beside_an_executed_order_leaves_it_in_doubt<F: Flavour>() {
    // 3938 is a warning [Codes B.3], and a warning does
    // not reject an order [Formals B.7.5.2]: with 0020 beside it the order
    // was executed. The lock is reported all the same.
    use kontofux_fints_testkit::bank::{Sca, Transaction};
    let added = Reshape::add(Target::Message, ReturnCode::ACCESS_LOCKED_FOR_NOW);
    let scenario = Scenario::new()
        .sca(Transaction::CreditTransfer, Sca::Exempt)
        .reshape(At::Transaction(Transaction::CreditTransfer), [added]);
    let (bank, mut access) = stored::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer(1)).unwrap_err();

    let Error::InDoubt(doubt) = &error else { panic!("expected the order in doubt, got {error:?}") };
    assert!(matches!(doubt.credentials_refusal(), Some(Error::AccessLocked(_))), "{doubt:?}");
    assert_eq!(error.remedy(), Remedy::ContactBank);
    assert_eq!(access.orders_in_doubt().len(), 1);
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_unreadable_answer_to_a_login_is_never_retried_without_the_user<F: Flavour>() {
    // A refused PIN is seen only in an answer that can be
    // read; an application that retried "later" on its own would send a
    // wrong PIN again and again [Codes B.4 9942].
    use kontofux_fints::error::ProtocolError;
    use kontofux_fints_testkit::bank::Fault;
    let bank = MockBank::new(Scenario::new().fault(At::Login, Fault::Garbage));
    let mut access = ready::<F>(&bank);

    let error = access.open(&fixtures::credentials()).unwrap_err();

    assert!(matches!(error, Error::Protocol(ProtocolError::UnreadInitialisation(_))), "{error:?}");
    assert_eq!(error.remedy(), Remedy::RetryWithUser);
    assert!(!error.is_retryable());
}

fn a_refused_approval_of_a_login_is_no_wrong_pin<F: Flavour>() {
    // [Codes B.4] 9941 means "TAN ungültig" or "Signatur
    // ungültig"; referred to the HKTAN of a status request it refuses the
    // approval, not the PIN. A user told otherwise tries other PINs.
    use kontofux_fints::error::TanProblem;
    let hktan = Target::Segment(SegmentId::from_static("HKTAN"));
    let refused = [
        Reshape::Clear(hktan),
        Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
        Reshape::add(hktan, ReturnCode::TAN_INVALID),
    ];
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let scenario = Scenario::new()
        .tan_method(method)
        .login_sca(kontofux_fints_testkit::bank::Sca::Required)
        .reshape(At::StatusRequest, refused);
    let bank = MockBank::new(scenario);
    let mut access = ready::<F>(&bank);
    let credentials = fixtures::credentials();
    let challenge = decoupled(access.open(&credentials));
    let ended = bank.ledger().dialogs_ended();

    let error = access.resume(&credentials, challenge.poll()).unwrap_err();

    let Error::WrongTan(refusal) = &error else { panic!("expected a refused approval, got {error:?}") };
    assert_eq!(refusal.problem(), TanProblem::ApprovalRefused);
    assert_ne!(error.remedy(), Remedy::AskForPin);
    // Without 9800 the bank keeps the dialog: it is ended
    // [Formals C.4 "Jeder Dialog ist durch eine Dialogendenachricht zu
    // beenden"].
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1, "HKEND was sent");
}

fn new_login_data_end_the_dialog_and_name_the_new_ids<F: Flavour>() {
    // [Codes C.6] 3072 "Neue Anmeldedaten" (P1 user id, P2 customer id):
    // "muss das Kundenprodukt ... selbst eine Dialogendenachricht senden" and
    // use the new data from then on.
    let parameters = vec!["newuser".to_owned(), "newcustomer".to_owned()];
    let added = Reshape::Add { to: Target::Message, code: ReturnCode::NEW_LOGIN_DATA, parameters };
    let bank = MockBank::new(Scenario::new().reshape(At::Login, [added]));
    let mut access = ready::<F>(&bank);
    let ended = bank.ledger().dialogs_ended();

    let error = access.open(&fixtures::credentials()).unwrap_err();

    let Error::NewLoginData(refusal) = &error else { panic!("expected new login data, got {error:?}") };
    assert_eq!(refusal.new_user_id().unwrap().as_str(), "newuser");
    assert_eq!(refusal.new_customer_id().unwrap().as_str(), "newcustomer");
    assert_eq!(error.remedy(), Remedy::UpdateLoginData);
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1, "the dialog was ended");
}
