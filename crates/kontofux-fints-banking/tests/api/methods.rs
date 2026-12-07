//! What the facade tells about a TAN method beyond its name: how
//! it presents its challenge, read from the bank parameter data
//! (`HITANS`, PINTAN D "DK TAN-Verfahren", "Version DK-TAN-Verfahren",
//! "Technische Identifikation TAN-Verfahren", "Challenge strukturiert"),
//! never from the name the bank gives it for display.

use kontofux_fints_banking::{Step, TanMethodId, TanPresentation};
use kontofux_fints_testkit::bank::{MockBank, MockTanMethod, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::answer;
use crate::support::{Facade, Flavour};

both_facades!(
    each_method_says_how_it_presents_its_challenge_whatever_its_name,
    the_presentation_survives_the_saved_state,
);

fn id(code: u16) -> TanMethodId {
    TanMethodId::new(code).unwrap()
}

/// Methods whose names say the opposite of their parameters.
fn methods() -> Vec<MockTanMethod> {
    vec![
        MockTanMethod::two_step(id(910), "chipTAN optisch").dk_method("HHD", Some("1.4")).technical_id("HHD1.4"),
        MockTanMethod::two_step(id(911), "chipTAN manuell").dk_method("HHDOPT1", Some("1.4")),
        MockTanMethod::two_step(id(912), "pushTAN").dk_method("mobileTAN", None).structured_challenge(),
        MockTanMethod::two_step(id(913), "SMS").dk_method("App", None),
        MockTanMethod::two_step(id(914), "Karte").dk_method("HHDUSB1", Some("1.4")),
        MockTanMethod::two_step(id(915), "Generator"),
        MockTanMethod::decoupled(id(916), "SecureGo plus").dk_method("DecoupledPush", None),
    ]
}

fn synchronised<F: Flavour>(
    mock: &MockBank,
    state: kontofux_fints::state::AccessState,
) -> F::Bank<kontofux_fints::store::MemoryStore> {
    let mut bank = F::bank(mock, state);
    let credentials = fixtures::credentials();
    let mut step = bank.synchronize(&credentials).unwrap();
    while let Step::Challenge(challenge) = step {
        step = bank.resume(&credentials, answer(challenge)).unwrap();
    }
    bank
}

fn presentations<B: Facade>(bank: &B) -> Vec<(u16, TanPresentation)> {
    bank.tan_methods().iter().map(|method| (method.id().get(), method.presentation().clone())).collect()
}

fn each_method_says_how_it_presents_its_challenge_whatever_its_name<F: Flavour>() {
    let mock = MockBank::new(Scenario::new().tan_methods(methods()));
    let bank = synchronised::<F>(&mock, kontofux_fints::state::AccessState::new());

    assert_eq!(
        presentations(&bank),
        vec![
            (910, TanPresentation::ChipTan),
            (911, TanPresentation::ChipTanOptical),
            (912, TanPresentation::MobileTan),
            (913, TanPresentation::App),
            (914, TanPresentation::Other("HHDUSB1".to_owned())),
            (915, TanPresentation::Unclassified),
            (916, TanPresentation::DecoupledPush),
        ]
    );
    let methods = bank.tan_methods();
    assert_eq!(methods[0].presentation_version(), Some("1.4"));
    assert_eq!(methods[0].technical_id(), "HHD1.4");
    assert_eq!(methods[2].presentation_version(), None);
    assert!(methods[2].challenge_is_structured() && !methods[0].challenge_is_structured());
    assert!(methods[6].is_decoupled() && methods[6].presentation().is_decoupled());
    assert!(methods.iter().take(6).all(|method| !method.is_decoupled() && !method.presentation().is_decoupled()));
}

fn the_presentation_survives_the_saved_state<F: Flavour>() {
    let mock = MockBank::new(Scenario::new().tan_methods(methods()));
    let mut bank = synchronised::<F>(&mock, kontofux_fints::state::AccessState::new());
    let saved = bank.state_bytes();

    let restored = F::bank(&mock, kontofux_fints::state::AccessState::from_bytes(&saved).unwrap());

    assert_eq!(presentations(&restored), presentations(&bank));
    assert_eq!(restored.tan_methods()[0].technical_id(), "HHD1.4");
}
