//! The TAN media as the application manages them [PINTAN C.3]: a mobile
//! phone registered, activated with the code the bank sent, removed; a TAN
//! generator activated and synchronised. The user only types values.

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::EncodeError;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{
    ActivateMobile, ActivateTanGenerator, ChangeMobile, RegisterMobile, Removal, RemoveTanMedium,
    SynchronizeTanGenerator,
};
use kontofux_fints::sca::Step;
use kontofux_fints::types::Tan;
use kontofux_fints_testkit::bank::Ledger;
use kontofux_fints_testkit::bank::{MockAccount, MockBank, MockTanMedium, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use super::medium;
use crate::support::flow::{done, messages, ready, run, session, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_phone_is_registered_with_a_tan_and_activated_with_its_code,
    a_wrong_activation_code_is_declined_and_the_dialog_stays_usable,
    a_phone_number_with_letters_is_refused_before_sending,
    the_sms_account_is_named_where_the_bank_requires_it,
    a_phone_is_deleted_with_a_tan,
    a_generator_out_of_sync_is_synchronised_without_a_tan_in_a_dialog_of_its_own,
    a_generator_is_activated_with_counter_and_tan_where_the_bank_requires_them,
    a_generator_activation_challenge_holds_no_generator_tan,
    a_registration_goes_to_the_identifier_the_user_parameters_permit,
    a_registration_permitted_under_both_identifiers_uses_the_first,
    a_sparkasse_offering_the_first_versions_gets_hkmtf_1_and_hktml_1,
    a_code_beyond_eight_characters_is_refused_before_sending_with_hkmtf_1,
    a_sparkasse_offering_hktau_1_gets_the_card_with_counter_and_tan,
    a_card_kind_is_refused_before_sending_with_hktau_1,
    a_phone_is_renamed_and_renumbered_with_a_tan,
    a_change_of_an_unknown_phone_is_declined,
);

fn a_phone_is_registered_with_a_tan_and_activated_with_its_code<F: Flavour>() {
    // [PINTAN C.3.4.1.1] the registration (a new authentication device, so
    // with strong authentication); 3939: the activation code was sent by
    // SMS. [PINTAN C.3.4.2.1] the activation with the code. The medium is
    // then listed as active [PINTAN C.3.1].
    let scenario = Scenario::new().mobile_activation_code("ACT-4711");
    let (bank, mut access) = session::<F>(scenario);

    let registered = run(&mut access, RegisterMobile::new(medium("Zweithandy"), "01701234567")).unwrap();
    assert!(registered.value().activation_required());
    assert!(registered.feedback().contains(ReturnCode::new(3939).unwrap()));
    run(&mut access, ActivateMobile::new(medium("Zweithandy"), "ACT-4711")).unwrap();
    access.end(&fixtures::credentials()).unwrap();

    let services = bank.ledger().services().clone();
    assert_eq!(services.mobiles_registered(), [(medium("Zweithandy"), "01701234567".to_owned())]);
    assert_eq!(services.mobiles_activated(), [medium("Zweithandy")]);
    let media = done(access.list_tan_media(&fixtures::credentials())).into_value();
    assert!(media.iter().any(|listed| listed.name() == &medium("Zweithandy") && listed.is_active()));
}

fn a_wrong_activation_code_is_declined_and_the_dialog_stays_usable<F: Flavour>() {
    // [PINTAN C.3.4.2.1] 9939 "mobileTAN-Mobilrufnummer kann nicht
    // freigeschaltet werden": a declined request, not a broken dialog.
    let scenario = Scenario::new().mobile_activation_code("ACT-4711");
    let (bank, mut access) = session::<F>(scenario);
    run(&mut access, RegisterMobile::new(medium("Zweithandy"), "01701234567")).unwrap();

    let error = run(&mut access, ActivateMobile::new(medium("Zweithandy"), "WRONG")).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("expected a rejection, got {error:?}") };
    assert!(rejection.feedback().contains(ReturnCode::new(9939).unwrap()));
    assert!(access.dialog_state() != DialogState::Closed);
    assert!(bank.ledger().services().mobiles_activated().is_empty());
}

fn a_phone_number_with_letters_is_refused_before_sending<F: Flavour>() {
    // [PINTAN C.3.4.1.1] "Es sind nur Ziffern inklusive führender Nullen
    // erlaubt"; the national notation's separators ("0170/1234567",
    // "(0170) 1234567") are the only other characters.
    let (bank, mut access) = session::<F>(Scenario::new());
    let before = messages(&bank);

    let result = access.execute(&fixtures::credentials(), RegisterMobile::new(medium("X"), "0170-CALLME"));

    assert!(matches!(result, Err(Error::Invalid(_))), "{result:?}");
    assert_eq!(messages(&bank), before);
}

fn the_sms_account_is_named_where_the_bank_requires_it<F: Flavour>() {
    // [PINTAN C.3.4.1.1] SMS-Abbuchungskonto "M: SMS-Abbuchungskonto
    // erforderlich J/N (BPD) = J": refused before sending without it, sent
    // with it.
    let scenario = Scenario::new().mobile_parameters(true, false);
    let (bank, mut access) = session::<F>(scenario);
    let before = messages(&bank);

    let missing = access.execute(&fixtures::credentials(), RegisterMobile::new(medium("X"), "0170123"));
    assert!(matches!(missing, Err(Error::Invalid(EncodeError::Missing { field: "sms_account" }))), "{missing:?}");
    assert_eq!(messages(&bank), before);

    let named = RegisterMobile::new(medium("X"), "0170123").charge_sms_to(fixtures::account());
    run(&mut access, named).unwrap();
    assert_eq!(bank.ledger().services().mobiles_registered().len(), 1);
}

fn a_phone_is_deleted_with_a_tan<F: Flavour>() {
    // [PINTAN C.3.4.4.1] HKTML with class M, the medium name and "L"
    // (Löschen); the bank asks for a TAN (it changes the user's
    // authentication devices).
    let media = vec![MockTanMedium::active(fixtures::tan_medium()), MockTanMedium::active(medium("Zweithandy"))];
    let (bank, mut access) = session::<F>(Scenario::new().tan_media(media));

    let challenge =
        tan(access.execute(&fixtures::credentials(), RemoveTanMedium::mobile(medium("Zweithandy"), Removal::Delete)));
    let step = access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())).unwrap();

    assert!(matches!(step, Step::Done(_)));
    assert_eq!(bank.ledger().services().media_removed(), [(Some(medium("Zweithandy")), true)]);
}

fn a_generator_out_of_sync_is_synchronised_without_a_tan_in_a_dialog_of_its_own<F: Flavour>() {
    // [PINTAN B.4.3.1.4] "der nicht-TAN-pflichtige Geschäftsvorfall
    // TAN-Generator synchronisieren (HKTSY) ohne starke
    // Kundenauthentifizierung"; the initialisation names HKTSY; the dialog
    // is ended right after.
    let bank = MockBank::new(Scenario::new().tan_generator_out_of_sync());
    let mut access = ready::<F>(&bank);
    let ended = bank.ledger().dialogs_ended();

    let sync = SynchronizeTanGenerator::new(12345, Tan::new("987654".to_owned()));
    let reply = done(access.manage(&fixtures::credentials(), sync));

    assert!(reply.feedback().contains(ReturnCode::EXECUTED));
    let ledger = bank.ledger();
    assert_eq!(ledger.services().generator_syncs(), [12345]);
    let message = ledger.messages().iter().find(|message| message.contains("HKTSY")).expect("HKTSY was sent");
    assert_eq!(message.segments().len(), 1, "HKTSY alone, without HKTAN");
    assert_eq!(ledger.dialogs_ended(), ended + 1);
}

fn a_generator_is_activated_with_counter_and_tan_where_the_bank_requires_them<F: Flavour>() {
    // [PINTAN C.3.2] ATC and TAN "M: ... Eingabe von ATC und TAN
    // erforderlich (BPD) = J": refused before sending without them.
    let scenario = Scenario::new().tan_generator_confirmation_required(true);
    let (bank, mut access) = session::<F>(scenario);
    let before = messages(&bank);

    let unconfirmed = access.execute(&fixtures::credentials(), ActivateTanGenerator::card("5312345678"));
    assert!(matches!(unconfirmed, Err(Error::Invalid(EncodeError::Missing { field: "atc" }))), "{unconfirmed:?}");
    assert_eq!(messages(&bank), before);

    let confirmed = ActivateTanGenerator::card("5312345678").confirmed_by(12345, Tan::new("987654".to_owned()));
    run(&mut access, confirmed).unwrap();
    assert_eq!(bank.ledger().services().generators_activated(), ["5312345678".to_owned()]);
}

fn a_generator_activation_challenge_holds_no_generator_tan<F: Flavour>() {
    // [PINTAN C.3.2] "Das Kreditinstitut entscheidet selbst, ob dieser GV
    // TAN-pflichtig ist": the challenge that suspends the activation is
    // persisted; [ARCHITECTURE §15.1] the TAN the generator showed for the
    // activation (in HKTAU itself) must not be in it.
    let scenario = Scenario::new().tan_generator_confirmation_required(true);
    let (_bank, mut access) = session::<F>(scenario);
    let confirmed = ActivateTanGenerator::card("5312345678").confirmed_by(12345, Tan::new("987654".to_owned()));

    let challenge = tan(access.execute(&fixtures::credentials(), confirmed));

    let bytes = challenge.to_bytes();
    assert!(!bytes.windows(6).any(|window| window == b"987654"));
    assert!(!format!("{challenge:?}").contains("987654"));
}

/// Registers the second phone in a session of `scenario` and returns the
/// bank.
fn register_in<F: Flavour>(scenario: Scenario) -> MockBank {
    let (bank, mut access) = session::<F>(scenario);
    run(&mut access, RegisterMobile::new(medium("Zweithandy"), "0170/1234567")).unwrap();
    bank
}

fn a_registration_goes_to_the_identifier_the_user_parameters_permit<F: Flavour>() {
    // [PINTAN C.3.4.1.1] "Dieser Geschäftsvorfall kann auch mit der
    // Segmentkennung HKMTS verwendet werden ... und damit über die UPD eine
    // kundenspezifische Abrechnung der SMS-Kosten zu erreichen": the bank
    // offers both, the UPD permit HKMTS only.
    let account =
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(Transaction::RegisterMobile);
    let bank = register_in::<F>(Scenario::new().accounts(vec![account]));

    let ledger = bank.ledger();
    assert_eq!(ledger.submissions(Transaction::RegisterMobileSecond), 1);
    assert_eq!(ledger.submissions(Transaction::RegisterMobile), 0);
    // [PINTAN C.3.4.1.1] "Es sind nur Ziffern ... erlaubt": the separators
    // of the national notation are not sent.
    assert_eq!(ledger.services().mobiles_registered(), [(medium("Zweithandy"), "01701234567".to_owned())]);
}

fn a_registration_permitted_under_both_identifiers_uses_the_first<F: Flavour>() {
    let bank = register_in::<F>(Scenario::new());

    let ledger = bank.ledger();
    assert_eq!(ledger.submissions(Transaction::RegisterMobile), 1);
    assert_eq!(ledger.submissions(Transaction::RegisterMobileSecond), 0);
}

/// A scenario that offers phone activation, removal and generator
/// activation in the first versions only, as Sparkassen do
/// (`HIMTFS` 1, `HITMLS` 1, `HITAUS` 1 in their parameter data).
fn sparkasse(scenario: Scenario) -> Scenario {
    scenario
        .segment_versions(Transaction::ActivateMobile, &[1])
        .segment_versions(Transaction::RemoveTanMedium, &[1])
        .segment_versions(Transaction::ActivateTanGenerator, &[1])
}

/// The heads of the segments `id` the bank received: `HKMTF:3:1`.
fn sent_heads(ledger: &Ledger, id: &str) -> Vec<String> {
    let heads =
        ledger.sent(id).into_iter().map(|segment| segment.split(|byte| *byte == b'+').next().map(<[u8]>::to_vec));
    heads.map(|head| String::from_utf8(head.unwrap_or_default()).unwrap()).collect()
}

/// Whether every segment `id` the bank received has version `version`.
fn all_in_version(ledger: &Ledger, id: &str, version: u16) -> bool {
    let heads = sent_heads(ledger, id);
    !heads.is_empty() && heads.iter().all(|head| head.rsplit(':').next() == Some(version.to_string().as_str()))
}

fn a_sparkasse_offering_the_first_versions_gets_hkmtf_1_and_hktml_1<F: Flavour>() {
    // [PINTAN E.2.3.2.1] HKMTF 1: name and code, no class; [PINTAN
    // E.2.3.4.1] HKTML 1 with class M and the name.
    let scenario = sparkasse(Scenario::new().mobile_activation_code("ACT-4711"));
    let (bank, mut access) = session::<F>(scenario);
    run(&mut access, RegisterMobile::new(medium("Zweithandy"), "01701234567")).unwrap();

    run(&mut access, ActivateMobile::new(medium("Zweithandy"), "ACT-4711")).unwrap();
    run(&mut access, RemoveTanMedium::mobile(medium("Zweithandy"), Removal::Deactivate)).unwrap();

    let ledger = bank.ledger();
    assert_eq!(ledger.services().mobiles_activated(), [medium("Zweithandy")]);
    assert_eq!(ledger.services().media_removed(), [(Some(medium("Zweithandy")), false)]);
    assert!(all_in_version(&ledger, "HKMTF", 1), "{:?}", sent_heads(&ledger, "HKMTF"));
    assert!(all_in_version(&ledger, "HKTML", 1), "{:?}", sent_heads(&ledger, "HKTML"));
}

fn a_code_beyond_eight_characters_is_refused_before_sending_with_hkmtf_1<F: Flavour>() {
    // [PINTAN E.2.3.2.1 a)] Freischaltcode `an ..8` in version 1 (`..64`
    // from version 2 on).
    let (bank, mut access) = session::<F>(sparkasse(Scenario::new()));
    let before = messages(&bank);

    let result = access.execute(&fixtures::credentials(), ActivateMobile::new(medium("X"), "ACT-47110"));

    assert!(matches!(result, Err(Error::Invalid(EncodeError::Invalid { field: "activation_code" }))), "{result:?}");
    assert_eq!(messages(&bank), before);
}

fn a_sparkasse_offering_hktau_1_gets_the_card_with_counter_and_tan<F: Flavour>() {
    // [PINTAN E.2.2.1] ATC and TAN "M: ... Eingabe von ATC und TAN
    // erforderlich (BPD) = J" in HITAUS 1 too.
    let scenario = sparkasse(Scenario::new().tan_generator_confirmation_required(true));
    let (bank, mut access) = session::<F>(scenario);
    let before = messages(&bank);
    let unconfirmed = access.execute(&fixtures::credentials(), ActivateTanGenerator::card("5312345678"));
    assert!(matches!(unconfirmed, Err(Error::Invalid(EncodeError::Missing { field: "atc" }))), "{unconfirmed:?}");
    assert_eq!(messages(&bank), before);

    let confirmed = ActivateTanGenerator::card("5312345678").confirmed_by(12345, Tan::new("987654".to_owned()));
    run(&mut access, confirmed).unwrap();

    let ledger = bank.ledger();
    assert_eq!(ledger.services().generators_activated(), ["5312345678".to_owned()]);
    assert!(all_in_version(&ledger, "HKTAU", 1), "{:?}", sent_heads(&ledger, "HKTAU"));
}

fn a_card_kind_is_refused_before_sending_with_hktau_1<F: Flavour>() {
    // [PINTAN E.2.2.1 a)] version 1 has no Kartenart.
    let (bank, mut access) = session::<F>(sparkasse(Scenario::new()));
    let before = messages(&bank);

    let result = access.execute(&fixtures::credentials(), ActivateTanGenerator::card("5312345678").card_kind(1));

    assert!(matches!(result, Err(Error::Invalid(EncodeError::NotAllowed { field: "card_kind" }))), "{result:?}");
    assert_eq!(messages(&bank), before);
}

fn a_phone_is_renamed_and_renumbered_with_a_tan<F: Flavour>() {
    // [PINTAN C.3.4.3.1] HKMTA with the medium's old and new name and the
    // number; the bank lists the new name from then on.
    let media = vec![MockTanMedium::active(fixtures::tan_medium()), MockTanMedium::active(medium("Zweithandy"))];
    let (bank, mut access) = session::<F>(Scenario::new().tan_media(media));

    let change = ChangeMobile::new(medium("Zweithandy"), medium("Diensthandy"), "0170/7654321");
    let changed = run(&mut access, change).unwrap();
    access.end(&fixtures::credentials()).unwrap();

    assert!(!changed.value().activation_required());
    assert_eq!(bank.ledger().submissions(Transaction::ChangeMobile), 1);
    let media = done(access.list_tan_media(&fixtures::credentials())).into_value();
    let names: Vec<_> = media.iter().map(|listed| listed.name().as_str()).collect();
    assert!(names.contains(&"Diensthandy") && !names.contains(&"Zweithandy"), "{names:?}");
}

fn a_change_of_an_unknown_phone_is_declined<F: Flavour>() {
    // [PINTAN C.3.4.3.1] "Bezeichnung des TAN-Mediums alt": an existing,
    // activated medium; otherwise 9939, and the dialog stays usable.
    let (bank, mut access) = session::<F>(Scenario::new());

    let error = run(&mut access, ChangeMobile::new(medium("Unbekannt"), medium("Neu"), "0170123")).unwrap_err();

    let Error::Rejected(rejection) = &error else { panic!("expected a rejection, got {error:?}") };
    assert!(rejection.feedback().contains(ReturnCode::new(9939).unwrap()));
    assert!(access.dialog_state() != DialogState::Closed);
    assert_eq!(bank.ledger().submissions(Transaction::ChangeMobile), 1);
}
