//! The PIN as the application manages it [PINTAN C.1, C.2]: a change
//! authorised with a TAN, after which the application's credentials hold
//! the new PIN; a forced change in a dialog of its own; locking and lifting
//! a lock. The library never keeps a PIN: the application swaps its
//! credentials.

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::NotOffered;
use kontofux_fints::feedback::{Known, ReturnCode};
use kontofux_fints::op::{ChangePin, LockPin, UnlockPin};
use kontofux_fints::sca::Step;
use kontofux_fints::state::{AccessState, Availability, Service, TanNeed};
use kontofux_fints::types::Pin;
use kontofux_fints_testkit::bank::{At, Fault, MockAccount, MockBank, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, done, login, messages, ready, session, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_pin_change_is_authorised_with_a_tan_and_the_new_pin_is_valid_afterwards,
    the_old_pin_is_refused_after_a_change,
    a_pin_change_challenge_holds_no_pin,
    a_new_pin_outside_the_banks_limits_is_refused_before_sending,
    the_bank_names_the_length_of_a_pin,
    locking_and_unlocking_are_services_of_the_user,
    a_pin_change_without_an_answer_is_an_order_in_doubt,
    a_pin_change_in_doubt_leaves_no_pin_in_the_store,
    a_forced_pin_change_runs_alone_in_a_dialog_of_its_own,
    locking_the_access_needs_the_pin_only,
    the_access_is_locked_without_a_tan_in_a_dialog_of_its_own,
    a_locked_pin_is_unlocked_with_a_tan_in_a_dialog_of_its_own,
    a_change_without_a_challenge_ends_its_dialog_with_the_new_pin,
    a_forced_pin_change_is_named_at_the_login,
    pin_and_generator_warnings_at_the_login_leave_the_dialog_open,
    a_bank_that_authenticates_the_dialog_of_its_own_needs_an_ordinary_session,
);

/// Changes the PIN in the open dialog to [`fixtures::NEW_PIN`], answering the
/// TAN challenge, and ends the dialog with the new PIN.
fn change_pin<D: Driver>(access: &mut D) {
    let challenge = tan(access.execute(&fixtures::credentials(), ChangePin::new(&fixtures::new_pin())));
    let step = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap();
    assert!(matches!(step, Step::Done(_)), "the change is done: {step:?}");
    access.end(&fixtures::new_credentials()).expect("the dialog ends with the new PIN");
}

fn a_pin_change_is_authorised_with_a_tan_and_the_new_pin_is_valid_afterwards<F: Flavour>() {
    // [PINTAN C.1.1] "Hinweis: mit Einführung der starken
    // Kundenauthentifizierung muss eine PIN-Änderung obligatorisch mit einer
    // TAN authentifiziert werden"; [B.4.3.1.1] the dialog is ended right
    // after the confirmation.
    let (bank, mut access) = session::<F>(Scenario::new());

    change_pin(&mut access);

    assert_eq!(bank.ledger().services().pin_changes(), 1);
    assert_eq!(bank.ledger().refused_pins(), 0, "nothing was signed with a PIN the bank no longer accepts");
    let step = access.open(&fixtures::new_credentials()).expect("the new PIN opens a dialog");
    assert!(matches!(step, Step::Done(_)));
}

fn the_old_pin_is_refused_after_a_change<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    change_pin(&mut access);

    let error = access.open(&fixtures::credentials()).unwrap_err();

    assert!(matches!(error, Error::WrongPin(_)), "expected a wrong PIN, got {error:?}");
    assert_eq!(bank.ledger().refused_pins(), 1);
}

fn a_pin_change_challenge_holds_no_pin<F: Flavour>() {
    // [ARCHITECTURE §15.1] a PIN is never persisted: the challenge that
    // suspends the change is persisted, the new PIN must not be in it.
    let (_bank, mut access) = session::<F>(Scenario::new());

    let challenge = tan(access.execute(&fixtures::credentials(), ChangePin::new(&fixtures::new_pin())));

    let bytes = challenge.to_bytes();
    let new = fixtures::NEW_PIN.as_bytes();
    assert!(!bytes.windows(new.len()).any(|window| window == new));
    assert!(!format!("{challenge:?}").contains(fixtures::NEW_PIN));
}

fn a_new_pin_outside_the_banks_limits_is_refused_before_sending<F: Flavour>() {
    // [PINTAN B.8.1] HIPINS "Minimale PIN-Länge" (5 at the mock bank),
    // "Maximale PIN-Länge" (20): a PIN the bank would refuse is not sent.
    let (bank, mut access) = session::<F>(Scenario::new());
    let before = messages(&bank);

    for pin in ["1234", "123456789012345678901"] {
        let result = access.execute(&fixtures::credentials(), ChangePin::new(&Pin::new(pin.to_owned())));
        assert!(matches!(result, Err(Error::Invalid(_))), "{pin}: {result:?}");
    }
    assert_eq!(messages(&bank), before);
    assert!(access.dialog_state() != DialogState::Closed);
}

fn the_bank_names_the_length_of_a_pin<F: Flavour>() {
    // [PINTAN B.8.1] "Minimale PIN-Länge" and "Maximale PIN-Länge", both
    // optional: what is refused is what the capabilities say.
    let length = |scenario: Scenario| {
        let (_bank, access) = session::<F>(scenario);
        let length = access.state().capabilities().pin_length();
        (length.min, length.max)
    };
    assert_eq!(length(Scenario::new()), (Some(5), Some(20)));
    assert_eq!(length(Scenario::new().pin_length(Some(6), None)), (Some(6), None));
    assert_eq!(length(Scenario::new().pin_length(None, None)), (None, None));
    let empty = AccessState::new().capabilities().pin_length();
    assert_eq!((empty.min, empty.max), (None, None), "without parameter data");

    let (_bank, mut access) = session::<F>(Scenario::new().pin_length(None, Some(6)));
    let change = |pin: &str| ChangePin::new(&Pin::new(pin.to_owned()));
    let refused = access.execute(&fixtures::credentials(), change("1234567"));
    assert!(matches!(refused, Err(Error::Invalid(EncodeError::TooLong { field: "pin", max: 6 }))), "{refused:?}");
    let refused = access.execute(&fixtures::credentials(), change(""));
    assert!(matches!(refused, Err(Error::Invalid(EncodeError::Invalid { field: "pin" }))), "{refused:?}");
    assert!(access.execute(&fixtures::credentials(), change("1234")).is_ok(), "no minimum");
}

fn locking_and_unlocking_are_services_of_the_user<F: Flavour>() {
    // [PINTAN C.2.2, C.2.3] they name no account, and the library sends
    // them wherever the bank offers them, whatever the UPD list.
    let (lock, unlock) = (Transaction::LockPin, Transaction::UnlockPin);
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(lock).forbid(unlock);
    let (_bank, mut access) = session::<F>(Scenario::new().accounts(vec![account]));
    let known = access.state().user().unwrap().accounts()[0].clone();
    for account in [None, Some(&known)] {
        let service = |service| access.state().capabilities().service(service, account);
        assert_eq!(service(Service::AccessLock), Availability::Offered { tan: TanNeed::NotRequired });
        assert_eq!(service(Service::PinUnlock), Availability::Offered { tan: TanNeed::Required });
    }
    done(access.execute(&fixtures::credentials(), LockPin::new()));

    let (_bank, mut access) = session::<F>(Scenario::new().not_offered(lock).not_offered(unlock));
    for service in [Service::AccessLock, Service::PinUnlock] {
        assert_eq!(access.state().capabilities().service(service, None), Availability::NotOffered, "{service:?}");
    }
    assert!(matches!(access.execute(&fixtures::credentials(), LockPin::new()), Err(Error::NotOffered(_))));
}

/// A PIN change whose authorising message got no answer, with the store
/// that recorded its intent, and the error of that answer.
fn pin_change_in_doubt<F: Flavour>() -> (MockBank, F::Access<MemoryStore>, MemoryStore, Error) {
    let bank = MockBank::new(
        Scenario::new().fault(At::Authorisation, Fault::ConnectionLost(kontofux_fints::transport::Delivery::Unknown)),
    );
    let store = MemoryStore::new();
    let mut access = F::load(bank.setup(), &bank, store.clone()).unwrap();
    flow::set_up(&mut access);
    login(&mut access);
    let challenge = tan(access.execute(&fixtures::credentials(), ChangePin::new(&fixtures::new_pin())));
    let error = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap_err();
    (bank, access, store, error)
}

fn a_pin_change_without_an_answer_is_an_order_in_doubt<F: Flavour>() {
    // [ARCHITECTURE §11.1] a request that may change the PIN is recorded
    // before it is sent: when its answer is lost, the application learns
    // that the bank may or may not have the new PIN.
    let (_bank, access, _store, error) = pin_change_in_doubt::<F>();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    let [intent] = access.orders_in_doubt() else { panic!("one order in doubt") };
    assert_eq!(intent.order().kind(), kontofux_fints::op::OperationKind::ChangePin);
}

fn a_pin_change_in_doubt_leaves_no_pin_in_the_store<F: Flavour>() {
    // [ARCHITECTURE §15.1] "credentials are ... never stored in dialogs,
    // state, continuations or store records": the intent of a PIN change
    // names the order, neither the old nor the new PIN.
    let (bank, _access, store, _error) = pin_change_in_doubt::<F>();

    let record = store.record(bank.setup().access()).expect("the intent is stored");
    for pin in [fixtures::PIN, fixtures::NEW_PIN] {
        let found = record.bytes().windows(pin.len()).any(|window| window == pin.as_bytes());
        assert!(!found, "the store holds the PIN {pin}");
    }
}

fn a_forced_pin_change_runs_alone_in_a_dialog_of_its_own<F: Flavour>() {
    // [PINTAN B.4.3.1.2] after 3916 the PIN change goes into a dialog
    // whose initialisation names HKPAE in HKTAN; HKPAE follows in the next
    // message, alone; the TAN authorises it; the dialog is ended.
    let bank = MockBank::new(Scenario::new().pin_change_required());
    let mut access = ready::<F>(&bank);
    let opening = login(&mut access);
    assert!(opening.feedback().contains(ReturnCode::new(3916).unwrap()));
    access.end(&fixtures::credentials()).unwrap();
    let ended = bank.ledger().dialogs_ended();

    let challenge = tan(access.manage(&fixtures::credentials(), ChangePin::new(&fixtures::new_pin())));
    let Step::Done(_) = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap() else {
        panic!("the TAN completes the change")
    };

    // The dialog of its own is ended by the access, with the new PIN.
    assert_eq!(access.dialog_state(), DialogState::Closed);
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    assert_eq!(bank.ledger().refused_pins(), 0);

    let ledger = bank.ledger();
    let change = ledger.messages().iter().position(|message| message.contains("HKPAE")).expect("HKPAE was sent");
    let init = &ledger.messages()[change - 1];
    assert!(init.contains("HKIDN") && init.contains("HKTAN") && !init.contains("HKPAE"));
    assert_eq!(ledger.messages()[change].segments().len(), 2, "HKPAE and its HKTAN only");
    assert_eq!(ledger.services().pin_changes(), 1);
}

fn locking_the_access_needs_the_pin_only<F: Flavour>() {
    // [PINTAN C.2.2] HKPSP with a valid PIN, no TAN; afterwards the bank
    // refuses the PIN as locked [Codes 9930].
    let (bank, mut access) = session::<F>(Scenario::new());

    let step = access.execute(&fixtures::credentials(), LockPin::new()).unwrap();

    assert!(matches!(step, Step::Done(_)), "no TAN for a lock: {step:?}");
    assert_eq!(bank.ledger().services().pin_locks(), 1);
    access.end(&fixtures::credentials()).unwrap();
    let error = access.open(&fixtures::credentials()).unwrap_err();
    let Error::AccessLocked(refused) = &error else { panic!("expected a locked access, got {error:?}") };
    assert_eq!(refused.codes(), [ReturnCode::PIN_LOCKED]);
}

fn the_access_is_locked_without_a_tan_in_a_dialog_of_its_own<F: Flavour>() {
    // [PINTAN B.4.3.1] "PIN Sperren HKPSP" is one of the management
    // transactions the bank admits without strong customer authentication,
    // alone in a dialog whose HKTAN names it: a user who lost the TAN
    // device can still lock the access. [PINTAN C.2.2] a valid PIN only.
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);

    let reply = done(access.manage(&fixtures::credentials(), LockPin::new()));

    assert!(reply.feedback().contains(ReturnCode::EXECUTED));
    let ledger = bank.ledger();
    assert_eq!(ledger.services().pin_locks(), 1);
    let lock = ledger.messages().iter().find(|message| message.contains("HKPSP")).expect("HKPSP was sent");
    assert_eq!(lock.segments().len(), 1, "HKPSP alone, without HKTAN");
    let init = ledger.messages().iter().rev().find(|message| message.dialog().is_none()).expect("an initialisation");
    assert!(init.contains("HKTAN"), "the initialisation names HKPSP in HKTAN");
}

fn a_locked_pin_is_unlocked_with_a_tan_in_a_dialog_of_its_own<F: Flavour>() {
    // [PINTAN C.2.3] "kann das Konto durch die Eingabe der richtigen PIN und
    // einer gültigen TAN wieder entsperrt werden", in a dialog that carries
    // nothing else.
    let bank = MockBank::new(Scenario::new().pin_locked());
    let mut access = ready::<F>(&bank);
    let Err(Error::AccessLocked(refused)) = access.open(&fixtures::credentials()) else { panic!("the PIN is locked") };
    assert_eq!(refused.codes(), [ReturnCode::PIN_LOCKED]);

    let challenge = tan(access.manage(&fixtures::credentials(), UnlockPin::new()));
    let Step::Done(_) = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap() else {
        panic!("the TAN lifts the lock")
    };
    assert_eq!(access.dialog_state(), DialogState::Closed, "the dialog of its own is ended");

    assert_eq!(bank.ledger().services().pin_unlocks(), 1);
    assert!(access.open(&fixtures::credentials()).is_ok(), "the PIN works again");
}

fn a_change_without_a_challenge_ends_its_dialog_with_the_new_pin<F: Flavour>() {
    // [PINTAN B.4.3.1.1] "Unmittelbar nach Bestätigung ... muss der Dialog
    // ... geschlossen werden": where the bank confirms the change at once,
    // `manage` ends the dialog itself, signed with the new PIN, the valid
    // one from the confirmation on.
    let bank = MockBank::new(Scenario::new().pin_change_required().sca(Transaction::ChangePin, Sca::Exempt));
    let mut access = ready::<F>(&bank);
    let ended = bank.ledger().dialogs_ended();

    let reply = done(access.manage(&fixtures::credentials(), ChangePin::new(&fixtures::new_pin())));

    assert!(reply.diagnostics().is_empty(), "the dialog end was accepted: {:?}", reply.diagnostics());
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    assert_eq!(bank.ledger().refused_pins(), 0, "the end was signed with the new PIN");
    assert!(access.open(&fixtures::new_credentials()).is_ok());
}

fn a_forced_pin_change_is_named_at_the_login<F: Flavour>() {
    // [Codes B.3] 3916 "PIN muss wegen erstmaliger Anmeldung zwangsweise
    // geändert werden" is a warning: the dialog opens, and the code says
    // what the application must do [PINTAN B.4.3.1.2].
    let bank = MockBank::new(Scenario::new().pin_change_required());
    let mut access = ready::<F>(&bank);

    let opening = login(&mut access);

    let forced = opening.feedback().find(ReturnCode::PIN_CHANGE_FORCED).expect("3916 at the login");
    assert_eq!(forced.code().known(), Some(Known::PinChangeForced));
    assert!(access.dialog_state() == DialogState::Open);
}

fn pin_and_generator_warnings_at_the_login_leave_the_dialog_open<F: Flavour>() {
    // [Codes B.3] 3931 (PIN or TAN generator locked, to be lifted with
    // HKPSA or HKTSY), 3932 (a PIN change first): warnings, not refusals of
    // the credentials; the application reads them from the opening reply.
    // (3938 "Zugang vorläufig gesperrt" ends the login: `credentials.rs`.)
    let scenario = Scenario::new()
        .tan_generator_out_of_sync()
        .login_warning(ReturnCode::PIN_CHANGE_REQUIRED, "Bitte führen Sie zunächst eine PIN-Änderung durch.");
    let bank = MockBank::new(scenario);
    let mut access = flow::ready::<F>(&bank);

    let opening = login(&mut access);

    let feedback = opening.feedback();
    let known: Vec<_> = feedback.warnings().filter_map(|warning| warning.code().known()).collect();
    for expected in [Known::LockedUnlockable, Known::PinChangeRequired] {
        assert!(known.contains(&expected), "{expected:?} in {known:?}");
    }
    assert!(access.dialog_state() == DialogState::Open);
    access.end(&fixtures::credentials()).expect("the dialog is open");
}

fn a_bank_that_authenticates_the_dialog_of_its_own_needs_an_ordinary_session<F: Flavour>() {
    // [PINTAN B.4.3.1] the dialog of its own exists so that the bank can
    // admit the transaction without strong customer authentication; a bank
    // that asks for it at the initialisation does not. `manage` gives that
    // dialog up (ending it) and says so; the lock works in a session.
    let scenario = Scenario::new().login_sca(Sca::Required).management_dialogs_authenticated();
    let bank = MockBank::new(scenario);
    let mut access = ready::<F>(&bank);
    let ended = bank.ledger().dialogs_ended();

    let result = access.manage(&fixtures::credentials(), LockPin::new());

    let Err(Error::NotOffered(NotOffered::AuthenticationRequired { segment })) = &result else {
        panic!("expected AuthenticationRequired, got {result:?}")
    };
    assert_eq!(segment.as_str(), "HKPSP");
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1, "the dialog was ended");
    assert_eq!(bank.ledger().services().pin_locks(), 0, "the lock was not sent");
    login(&mut access);
    let step = access.execute(&fixtures::credentials(), LockPin::new()).unwrap();
    assert!(matches!(step, Step::Done(_)));
}
