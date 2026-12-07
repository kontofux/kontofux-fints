//! The facade owns the dialog (docs/API.md §3.4): while a
//! call waits inside a challenge, everything else is `Busy` before anything
//! is sent; `resume` continues whatever returned the challenge, the
//! pass-through `execute`/`resume_execute` runs any operation of the
//! protocol library in the facade's dialog (the instant payment status
//! included), and a challenge is resumed after a restart.

use kontofux_fints::sca::Challenge;
use kontofux_fints_banking::ops::{Balance, CreditTransfer, InstantStatus};
use kontofux_fints_banking::{Error, Period, Speed, Step, Transfer};
use kontofux_fints_testkit::bank::{InstantOutcome, MockBalance, MockBank, MockTanMethod, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, challenge, done, logged_in, login, messages, tan};
use crate::support::{Facade, Flavour, prepared};

both_facades!(
    every_call_while_a_challenge_waits_is_busy_and_sends_nothing,
    a_challenge_given_to_the_wrong_resume_is_busy_and_sends_nothing,
    a_dropped_challenge_frees_the_facade_for_a_new_login,
    any_operation_runs_in_the_facades_dialog,
    a_challenge_of_execute_is_answered_with_resume_execute,
    the_instant_payment_status_is_asked_in_the_facades_dialog,
    a_pending_approval_is_resumed_after_a_restart,
    a_login_refused_for_the_system_id_synchronises_once_and_logs_in,
    a_refused_pin_in_the_resynchronisation_is_reported_as_a_wrong_pin,
    a_discarded_approval_leaves_its_order_in_doubt,
    a_cancelled_approval_is_in_doubt_and_keeps_the_dialog,
);

fn balance() -> MockBalance {
    MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2))
}

fn transfer(n: u32) -> Transfer {
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250))
        .reference(fixtures::order_ref(n))
}

fn every_call_while_a_challenge_waits_is_busy_and_sends_nothing<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance()).sca(Transaction::Balance, Sca::Required));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let waiting = tan(bank.balance(&credentials, &account));
    let sent = messages(&mock);

    let busy = |result: Result<(), Error>| matches!(result, Err(Error::Busy));
    assert!(busy(bank.accounts(&credentials).map(drop)));
    assert!(busy(bank.transactions(&credentials, &account, Period::all()).map(drop)));
    assert!(busy(bank.execute(&credentials, Balance::of(&account)).map(drop)));
    assert!(busy(flow::transfer(&mut bank, &account, &transfer(1), Speed::Standard).map(drop)));
    assert!(busy(bank.logout(&credentials).map(drop)));
    assert!(busy(bank.login(&credentials).map(drop)));
    assert_eq!(messages(&mock), sent);

    let reply = done(bank.resume(&credentials, waiting.answer(fixtures::tan())));
    assert_eq!(reply.value().booked().amount(), fixtures::euros(100));
}

fn a_challenge_given_to_the_wrong_resume_is_busy_and_sends_nothing<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance()).sca(Transaction::Balance, Sca::Required));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let facade_call = tan(bank.balance(&credentials, &account));
    let sent = messages(&mock);

    let wrong = bank.resume_execute(&credentials, facade_call.answer(fixtures::tan()));

    assert!(matches!(wrong, Err(Error::Busy)), "{wrong:?}");
    assert_eq!(messages(&mock), sent);
}

fn a_dropped_challenge_frees_the_facade_for_a_new_login<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance()).sca(Transaction::Balance, Sca::Required));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    drop(tan(bank.balance(&credentials, &account)));

    assert!(!bank.is_logged_in(), "a dropped challenge closes its dialog");
    login(&mut bank);

    done(bank.accounts(&credentials));
}

fn any_operation_runs_in_the_facades_dialog<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance()));
    let account = flow::first_account(&mut bank);
    let opened = mock.ledger().dialogs_opened();

    let reply = done(bank.execute(&fixtures::credentials(), Balance::of(&account)));

    assert_eq!(reply.value().booked().amount(), fixtures::euros(100));
    assert_eq!(mock.ledger().dialogs_opened(), opened, "in the open dialog");
    done(bank.accounts(&fixtures::credentials()));
}

fn a_challenge_of_execute_is_answered_with_resume_execute<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance()).sca(Transaction::Balance, Sca::Required));
    let account = flow::first_account(&mut bank);
    let credentials = fixtures::credentials();
    let raw = tan(bank.execute(&credentials, Balance::of(&account)));
    let sent = messages(&mock);

    let Err(Error::Busy) = bank.accounts(&credentials) else { panic!("busy while the raw call waits") };
    assert_eq!(messages(&mock), sent);
    let reply = done(bank.resume_execute(&credentials, raw.answer(fixtures::tan())));

    assert_eq!(reply.value().booked().amount(), fixtures::euros(100));
}

fn the_instant_payment_status_is_asked_in_the_facades_dialog<F: Flavour>() {
    // [Messages C.10.2.9.2] HKIPS is mandatory where instant payments are
    // offered: a receipt that is not final is asked about.
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().instant_outcome(InstantOutcome::Pending { queries: 1 }));
    let account = flow::first_account(&mut bank);
    let order = bank.prepare_transfer(&account, &transfer(1), Speed::Instant).unwrap();
    let step = bank.submit(&fixtures::credentials(), order).unwrap();
    let receipt = flow::finish(&mut bank, step).unwrap();
    let order_id = receipt.value().order_id().expect("the bank's order id").clone();

    let status = done(bank.instant_status(&fixtures::credentials(), &account, &order_id));
    let raw = done(bank.execute(&fixtures::credentials(), InstantStatus::of(&account, &order_id)));

    assert_eq!(status.value().order_id(), &order_id);
    assert_eq!(raw.value().order_id(), &order_id);
    assert!(status.value().status().is_some() & raw.value().status().is_some());
}

fn a_pending_approval_is_resumed_after_a_restart<F: Flavour>() {
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(0);
    let mock = MockBank::new(Scenario::new().tan_method(method));
    let store = MemoryStore::new();
    let mut first = F::stored(&mock, prepared(&mock), store.clone()).unwrap();
    login(&mut first);
    let account = flow::first_account(&mut first);
    drop(challenge(flow::transfer(&mut first, &account, &transfer(1), Speed::Standard)));
    drop(first);

    let mut restarted = F::stored(&mock, prepared(&mock), store).unwrap();
    let pending = restarted.pending_challenge().expect("the challenge in the store");
    let Ok(Challenge::Decoupled(approval)) = pending.downcast::<CreditTransfer>() else { panic!("an approval") };
    let receipt = done(restarted.resume(&fixtures::credentials(), approval.poll()));

    assert!(receipt.value().processing_reference().is_some());
    assert_eq!(mock.ledger().executed().len(), 1);
    let accepted: Vec<_> = restarted.accepted_orders().iter().map(|order| order.id()).collect();
    assert_eq!(receipt.intent().into_iter().collect::<Vec<_>>(), accepted, "the receipt names its record");
    assert!(restarted.acknowledge(accepted[0]).unwrap());
    assert!(restarted.accepted_orders().is_empty());
}

fn a_login_refused_for_the_system_id_synchronises_once_and_logs_in<F: Flavour>() {
    // [Codes B.4] 9391 "Neue Kundensystem-ID holen" (Sparkassen since
    // 2024-10-07): resynchronise on `Remedy::Resynchronize`.
    use kontofux_fints::feedback::ReturnCode;
    use kontofux_fints::types::SegmentId;
    use kontofux_fints_testkit::bank::{At, Reshape, Target};
    let hkidn = Target::Segment(SegmentId::from_static("HKIDN"));
    let refusal =
        [Reshape::MessageCode(ReturnCode::DIALOG_ABORTED), Reshape::add(hkidn, ReturnCode::NEW_SYSTEM_ID_REQUIRED)];
    let mock = MockBank::new(Scenario::new().reshape(At::Login, refusal));
    let mut bank = F::bank(&mock, prepared(&mock));
    let issued = mock.ledger().system_ids_issued();

    let step = bank.login(&fixtures::credentials()).unwrap();

    assert!(matches!(step, Step::Done(_)));
    assert!(bank.is_logged_in());
    assert_eq!(mock.ledger().system_ids_issued(), issued + 1, "one new system id");
}

fn a_refused_pin_in_the_resynchronisation_is_reported_as_a_wrong_pin<F: Flavour>() {
    // A bank that checks the system id before the PIN
    // refuses the login with 9391 alone; the synchronisation with the same
    // mistyped PIN is refused with 9942 [Codes B.4]. The application must
    // learn that the PIN was refused, not be told to synchronise again.
    use kontofux_fints::error::Remedy;
    use kontofux_fints::feedback::ReturnCode;
    use kontofux_fints::types::SegmentId;
    use kontofux_fints_testkit::bank::{At, Reshape, Target};
    let hkidn = Target::Segment(SegmentId::from_static("HKIDN"));
    let refusal = [
        Reshape::Remove(ReturnCode::PIN_INVALID),
        Reshape::MessageCode(ReturnCode::DIALOG_ABORTED),
        Reshape::add(hkidn, ReturnCode::NEW_SYSTEM_ID_REQUIRED),
    ];
    let mock = MockBank::new(Scenario::new().reshape(At::Login, refusal));
    let mut bank = F::bank(&mock, prepared(&mock));
    let issued = mock.ledger().system_ids_issued();
    let refused = mock.ledger().refused_pins();

    let error = bank.login(&fixtures::wrong_credentials()).unwrap_err();

    assert!(matches!(error, Error::WrongPin(_)), "{error:?}");
    assert_eq!(error.remedy(), Remedy::AskForPin);
    assert_eq!(mock.ledger().refused_pins(), refused + 2, "the login and one synchronisation, nothing more");
    assert_eq!(mock.ledger().system_ids_issued(), issued);
}

fn a_discarded_approval_leaves_its_order_in_doubt<F: Flavour>() {
    // A decoupled approval may have been given on the other device: whether
    // the bank executes on it alone is not specified (PINTAN B.4.2.2).
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let mock = MockBank::new(Scenario::new().tan_method(method));
    let store = MemoryStore::new();
    let mut first = F::stored(&mock, prepared(&mock), store.clone()).unwrap();
    login(&mut first);
    let account = flow::first_account(&mut first);
    drop(challenge(flow::transfer(&mut first, &account, &transfer(2), Speed::Standard)));
    drop(first);
    let mut restarted = F::stored(&mock, prepared(&mock), store).unwrap();

    assert!(restarted.discard_challenge().unwrap());

    assert!(restarted.pending_challenge().is_none());
    let doubted: Vec<_> = restarted.orders_in_doubt().iter().map(|order| order.reference().cloned()).collect();
    assert_eq!(doubted, [Some(fixtures::order_ref(2))]);
}

fn a_cancelled_approval_is_in_doubt_and_keeps_the_dialog<F: Flavour>() {
    // Cancelling sends nothing and keeps the dialog; the error
    // says so, or an application that logged in again would get `Busy`.
    use kontofux_fints::error::DialogFate;
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().tan_method(method));
    let account = flow::first_account(&mut bank);
    let Challenge::Decoupled(approval) = challenge(flow::transfer(&mut bank, &account, &transfer(3), Speed::Standard))
    else {
        panic!("an approval")
    };

    let error = bank.resume(&fixtures::credentials(), approval.cancel()).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert!(bank.is_logged_in());
}
