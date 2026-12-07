//! First-time setup: bank parameters from an anonymous dialog,
//! synchronisation, and the TAN method and medium as decisions on the state
//! (ARCHITECTURE §10.2, §11, §12.2; GUIDE "Setup").

use kontofux_fints::Error;
use kontofux_fints::error::{DialogFate, ProtocolError, SetupRequired};
use kontofux_fints::feedback::Diagnostic;
use kontofux_fints::sca::Challenge;
use kontofux_fints::state::{AccessState, SetupError};
use kontofux_fints::types::TanMethodId;
use kontofux_fints_testkit::bank::{At, Fault, MockBank, MockTanMedium, MockTanMethod, Sca, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, fresh, ready};
use crate::support::{Driver, Flavour};

fn two_methods() -> Scenario {
    Scenario::new().tan_methods(vec![
        MockTanMethod::two_step(fixtures::tan_method(), "TAN per SMS"),
        MockTanMethod::decoupled(fixtures::decoupled_method(), "App"),
    ])
}

fn medium_required() -> Scenario {
    Scenario::new().tan_method(MockTanMethod::two_step(fixtures::tan_method(), "chipTAN").medium_required()).tan_media(
        vec![
            MockTanMedium::inactive(kontofux_fints::types::TanMediumName::new("Old card").unwrap()),
            MockTanMedium::active(fixtures::tan_medium()),
        ],
    )
}

both_drivers!(
    the_anonymous_dialog_fetches_the_bank_parameters,
    a_refused_anonymous_dialog_leaves_the_state_as_it_was,
    synchronising_obtains_system_id_parameter_data_and_tan_methods,
    synchronising_ends_its_own_dialog,
    the_only_two_step_method_is_selected_by_synchronising,
    with_several_methods_the_choice_is_the_applications,
    a_tan_method_the_bank_does_not_allow_cannot_be_chosen,
    a_tan_medium_is_chosen_from_a_dialog_of_its_own,
    a_synchronisation_can_need_the_user,
    a_synchronisation_refused_for_several_methods_asks_for_the_choice,
    a_synchronisation_with_a_method_that_needs_a_medium_asks_for_it_first,
    a_synchronisation_whose_dialog_cannot_be_ended_keeps_its_result,
    the_state_survives_as_bytes,
    a_state_of_another_access_is_refused_before_any_io,
);

fn the_anonymous_dialog_fetches_the_bank_parameters<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = fresh::<F>(&bank);

    let reply = access.fetch_bank_parameters().expect("anonymous dialog");

    let parameters = access.state().bank().expect("bank parameters");
    assert_eq!(parameters.name(), fixtures::BANK_NAME);
    assert_eq!(parameters.sepa_descriptors(), [fixtures::pain_001(), fixtures::camt_052()]);
    assert!(access.state().revision() > 0, "the state changed");
    assert!(access.state().system_id().is_none(), "an anonymous dialog assigns no system id");
    assert!(reply.diagnostics().is_empty());
    let ledger = bank.ledger();
    assert_eq!((ledger.anonymous_dialogs(), ledger.dialogs_ended()), (1, 1));
}

fn a_refused_anonymous_dialog_leaves_the_state_as_it_was<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().anonymous_dialogs(false));
    let mut access = fresh::<F>(&bank);

    let error = access.fetch_bank_parameters().unwrap_err();

    assert!(matches!(error, Error::Protocol(ProtocolError::Aborted(_))), "{error:?}");
    assert!(error.feedback().is_some_and(|feedback| feedback.has_errors()), "the bank's codes are kept");
    assert!(access.state().bank().is_none());
    assert_eq!(access.state().revision(), 0);
}

fn synchronising_obtains_system_id_parameter_data_and_tan_methods<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = fresh::<F>(&bank);

    let summary = done(access.synchronize(&fixtures::credentials())).into_value();

    assert!(summary.new_system_id());
    let state = access.state();
    assert!(state.system_id().is_some());
    assert!(state.bank().is_some());
    let accounts = state.user().expect("user parameters").accounts();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].reference().iban().map(|iban| iban.as_str()), Some(fixtures::IBAN));
    assert_eq!(accounts[0].holder(), fixtures::HOLDER);
    let methods: Vec<_> = state.tan_methods().iter().map(|method| method.id()).collect();
    assert_eq!(methods, [fixtures::tan_method()]);
    assert_eq!(bank.ledger().system_ids_issued(), 1);
}

fn synchronising_ends_its_own_dialog<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = fresh::<F>(&bank);

    done(access.synchronize(&fixtures::credentials()));

    let ledger = bank.ledger();
    assert_eq!((ledger.dialogs_opened(), ledger.dialogs_ended()), (1, 1));
    // The access is free: a dialog can be opened right away.
    flow::login(&mut access);
}

fn the_only_two_step_method_is_selected_by_synchronising<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = fresh::<F>(&bank);

    let summary = done(access.synchronize(&fixtures::credentials())).into_value();

    assert!(summary.tan_method_selected());
    assert_eq!(access.state().selected_tan_method().map(|method| method.id()), Some(fixtures::tan_method()));
}

fn with_several_methods_the_choice_is_the_applications<F: Flavour>() {
    let bank = MockBank::new(two_methods());
    let mut access = fresh::<F>(&bank);
    let summary = done(access.synchronize(&fixtures::credentials())).into_value();
    assert!(!summary.tan_method_selected());
    assert!(access.state().selected_tan_method().is_none());
    let sent = flow::messages(&bank);

    // Opening a dialog without the choice fails before anything is sent.
    let error = access.open(&fixtures::credentials()).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::TanMethod)), "{error:?}");
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert_eq!(flow::messages(&bank), sent);

    // The choice is a decision on the state, without I/O.
    access.select_tan_method(fixtures::decoupled_method()).unwrap();
    assert_eq!(flow::messages(&bank), sent);
    assert!(access.state().selected_tan_method().is_some_and(|method| method.is_decoupled()));

    flow::login(&mut access);
    assert_eq!(bank.ledger().tan_methods_used().last(), Some(&fixtures::decoupled_method()));
}

fn a_tan_method_the_bank_does_not_allow_cannot_be_chosen<F: Flavour>() {
    let bank = MockBank::new(two_methods());
    let mut access = fresh::<F>(&bank);
    done(access.synchronize(&fixtures::credentials()));
    let revision = access.state().revision();

    let unknown = TanMethodId::new(930).unwrap();
    assert_eq!(access.select_tan_method(unknown), Err(SetupError::UnknownTanMethod(unknown)));
    assert_eq!(access.state().revision(), revision, "a refused choice changes nothing");
}

fn a_tan_medium_is_chosen_from_a_dialog_of_its_own<F: Flavour>() {
    let bank = MockBank::new(medium_required());
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();
    done(access.synchronize(&credentials));
    assert!(access.state().tan_medium_required());

    // No ordinary dialog without a medium, and nothing is sent for trying.
    let sent = flow::messages(&bank);
    let error = access.open(&credentials).unwrap_err();
    assert!(matches!(error, Error::Setup(SetupRequired::TanMedium)), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);

    // The list comes from a dialog of its own, which is ended afterwards.
    let ended = bank.ledger().dialogs_ended();
    let media = done(access.list_tan_media(&credentials)).into_value();
    assert_eq!(bank.ledger().dialogs_ended(), ended + 1);
    let names: Vec<_> = media.iter().map(|medium| (medium.name().as_str(), medium.is_active())).collect();
    assert_eq!(names, [("Old card", false), (fixtures::TAN_MEDIUM, true)]);

    access.select_tan_medium(fixtures::tan_medium()).unwrap();
    assert_eq!(access.state().selected_tan_medium(), Some(&fixtures::tan_medium()));
    flow::login(&mut access);
}

fn a_synchronisation_can_need_the_user<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().login_sca(Sca::Required));
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();

    let Challenge::Tan(challenge) = flow::challenge(access.synchronize(&credentials)) else {
        panic!("the default method asks for a TAN");
    };
    let summary = done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    assert!(summary.value().new_system_id());
    assert_eq!(access.dialog_state(), kontofux_fints::blocking::DialogState::Closed, "ended by the access");
    assert!(access.state().system_id().is_some());
    assert_eq!(bank.ledger().dialogs_ended(), 1);
}

fn a_synchronisation_refused_for_several_methods_asks_for_the_choice<F: Flavour>() {
    // Sparkassen refuse the one-step synchronisation with 9075 and list
    // several methods in 3920 [PINTAN B.4.3.1, B.8.2; Codes B.4]: retrying
    // cannot help, the user must choose; then synchronise again.
    let bank = MockBank::new(two_methods().login_sca(Sca::Required));
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();

    let error = access.synchronize(&credentials).unwrap_err();

    assert_eq!(error.remedy(), kontofux_fints::error::Remedy::ChooseTanMethod, "{error:?}");
    assert!(error.feedback().is_some_and(|f| f.contains(kontofux_fints::feedback::ReturnCode::SCA_MISSING)));
    assert_eq!(access.state().tan_methods().len(), 2);
    access.select_tan_method(fixtures::tan_method()).unwrap();
    let Challenge::Tan(challenge) = flow::challenge(access.synchronize(&credentials)) else { panic!("a TAN") };
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));
    assert!(access.state().system_id().is_some());
}

fn a_synchronisation_with_a_method_that_needs_a_medium_asks_for_it_first<F: Flavour>() {
    // [PINTAN B.4.3.1.3] the bank ignores the filler for the medium only in
    // the dialog that lists the media; Sparkassen refuse it in the
    // synchronisation with 9955. The media are listed
    // before the first system id ("Erstzugang mit einem neuen
    // TAN-Verfahren"), then the synchronisation names the chosen one.
    let bank = MockBank::new(medium_required().login_sca(Sca::Required));
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();

    let error = access.synchronize(&credentials).unwrap_err();

    assert!(matches!(error, Error::Setup(SetupRequired::TanMedium)), "{error:?}");
    assert!(bank.ledger().tan_media_named().is_empty(), "no filler was sent as a medium");
    let media = done(access.list_tan_media(&credentials)).into_value();
    assert!(media.iter().any(|medium| medium.name() == &fixtures::tan_medium()));
    access.select_tan_medium(fixtures::tan_medium()).unwrap();
    let Challenge::Tan(challenge) = flow::challenge(access.synchronize(&credentials)) else { panic!("a TAN") };
    done(access.resume(&credentials, challenge.answer(fixtures::tan())));
    assert!(access.state().system_id().is_some());
}

fn a_synchronisation_whose_dialog_cannot_be_ended_keeps_its_result<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().fault(At::DialogEnd, Fault::Garbage));
    let mut access = fresh::<F>(&bank);

    let reply = done(access.synchronize(&fixtures::credentials()));

    assert!(reply.value().new_system_id(), "the bank's answer is not turned into an error");
    let ended = reply.diagnostics().iter().find_map(|diagnostic| match diagnostic {
        Diagnostic::DialogEnd(failure) => Some(failure),
        _ => None,
    });
    // The typed error is kept, not its description.
    let error = ended.expect("a dialog-end diagnostic").error().downcast_ref::<kontofux_fints::Error>();
    assert!(matches!(error, Some(kontofux_fints::Error::Protocol(_))), "{error:?}");
    assert!(access.state().system_id().is_some());
}

fn the_state_survives_as_bytes<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let first = ready::<F>(&bank);
    let bytes = first.state().to_bytes();

    let state = AccessState::from_bytes(&bytes).unwrap();
    assert_eq!(state.revision(), 0, "the revision is an in-memory counter");
    assert_eq!(state.system_id(), first.state().system_id());
    assert_eq!(state.selected_tan_method().map(|method| method.id()), Some(fixtures::tan_method()));
    assert_eq!(state.access(), Some(bank.setup().access()));

    // A new process goes on with the stored state: no second
    // synchronisation, the same system id.
    let mut second = F::build(bank.setup(), &bank, state);
    flow::login(&mut second);
    second.end(&fixtures::credentials()).unwrap();
    assert_eq!(bank.ledger().system_ids_issued(), 1);
}

fn a_state_of_another_access_is_refused_before_any_io<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let state = ready::<F>(&bank).state().clone();
    let other = fixtures::setup_for(fixtures::bank_code(), kontofux_fints::types::UserId::new("other-user").unwrap());
    let sent = flow::messages(&bank);

    let mut access = F::build(other, &bank, state);
    let error = access.open(&fixtures::credentials()).unwrap_err();

    assert!(matches!(error, Error::WrongAccess), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);
}

#[test]
fn a_state_that_was_never_used_belongs_to_no_access() {
    assert_eq!(AccessState::new().access(), None);
    assert!(AccessState::from_bytes(b"not a state").is_err());
}
