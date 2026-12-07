//! Unit tests of [`super`]: choices, one-step and unconfirmed methods.

use super::*;

#[test]
fn a_new_state_is_empty() {
    let state = AccessState::new();
    assert_eq!(state.revision(), 0);
    assert!(state.bank().is_none() && state.user().is_none() && state.system_id().is_none());
    assert!(state.tan_methods().is_empty());
    assert!(state.selected_tan_method().is_none());
    assert!(!state.tan_medium_required());
    assert!(state.observed().symptoms().is_empty());
}

#[test]
fn choices_are_validated_against_the_state() {
    let mut state = AccessState::new();
    let id = TanMethodId::new(912).unwrap();
    assert_eq!(state.select_tan_method(id), Err(SetupError::UnknownTanMethod(id)));
    assert_eq!(state.select_tan_medium(TanMediumName::new("Handy").unwrap()), Err(SetupError::NoTanMethod));
    assert_eq!(state.revision(), 0);
}

fn method(id: u16) -> TanMethodId {
    TanMethodId::new(id).unwrap()
}

#[test]
fn a_bank_without_hktan_6_or_a_3920_of_999_alone_means_the_one_step_procedure() {
    // [PINTAN B.4.3.1, B.8.2].
    let two_step = BankParameters::for_test(&[(912, 7)], &[7]);
    let one_step_bank = BankParameters::for_test(&[], &[1]);
    let state = |bank: &BankParameters, allowed: Vec<TanMethodId>| {
        let mut state = AccessState { bank: Some(bank.clone()), allowed, ..AccessState::default() };
        state.refresh_methods();
        state
    };
    assert!(!state(&two_step, vec![method(912)]).uses_one_step());
    assert!(state(&two_step, vec![TanMethodId::ONE_STEP]).uses_one_step());
    let ing = state(&one_step_bank, vec![method(900)]);
    assert!(ing.uses_one_step() && ing.tan_methods().is_empty());
    assert_eq!(ing.dialog_method(), Some(TanMethodId::ONE_STEP));
    assert!(!AccessState::new().uses_one_step(), "nothing known yet");
}

#[test]
fn without_3920_every_described_method_is_offered_unconfirmed() {
    // Banks that refuse the one-step dialog send no 3920 before a choice.
    let bank = BankParameters::for_test(&[(912, 7), (913, 7)], &[7]);
    let mut state = AccessState { bank: Some(bank), ..AccessState::default() };
    state.refresh_methods();
    assert_eq!(state.tan_methods().len(), 2);
    assert!(state.tan_methods().iter().all(|method| !method.is_confirmed()));
    state.select_tan_method(method(913)).unwrap();
    state.allowed = vec![method(912)];
    state.refresh_methods();
    assert!(state.tan_methods().iter().all(TanMethod::is_confirmed));
    assert!(state.selected_tan_method().is_none(), "3920 did not allow the choice");
}

#[test]
fn choosing_bumps_the_revision_once_per_change() {
    let id = TanMethodId::new(912).unwrap();
    let profile = super::methods::MethodProfile::for_test("pushTAN", true);
    let method = TanMethod { id, profile, medium_required: true, confirmed: true };
    let mut state = AccessState { tan_methods: vec![method], ..AccessState::default() };

    state.select_tan_method(id).unwrap();
    state.select_tan_method(id).unwrap();
    assert_eq!(state.revision(), 1);
    assert_eq!(state.selected_tan_method().unwrap().name(), "pushTAN");
    assert!(state.tan_medium_required());

    state.select_tan_medium(TanMediumName::new("Handy").unwrap()).unwrap();
    assert_eq!(state.revision(), 2);
    assert!(!state.tan_medium_required());
    assert_eq!(state.selected_tan_medium().unwrap().as_str(), "Handy");
}
