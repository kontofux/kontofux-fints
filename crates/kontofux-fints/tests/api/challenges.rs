//! Challenges are values: a TAN to enter, an approval to poll for, the TAN
//! medium to use. The library hands over what the bank sent and stops; the
//! application answers (ARCHITECTURE §10.1, §10.2; [PINTAN B.4.2]).

use std::time::Duration;

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::{DialogFate, TanProblem};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::limits::LimitKind;
use kontofux_fints::op::Accounts;
use kontofux_fints::outcome::OrderFate;
use kontofux_fints::sca::{Challenge, MatrixCode, Step};
use kontofux_fints_testkit::bank::{MockTanMedium, MockTanMethod, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, decoupled, done, session, tan, transfer};
use crate::support::{Driver, Flavour};

/// The bank's challenge text, with characters outside ASCII: shown as sent.
const CHALLENGE_TEXT: &str = "Überweisung über 12,50 EUR an Max Mustermann. Bitte TAN eingeben:";

fn decoupled_method() -> MockTanMethod {
    MockTanMethod::decoupled(fixtures::decoupled_method(), "App")
}

both_drivers!(
    a_tan_challenge_carries_what_the_bank_sent_unaltered,
    a_chiptan_challenge_is_passed_on_unaltered_and_is_no_image,
    the_answered_tan_executes_the_order_once,
    a_wrong_tan_is_declined_and_the_session_stays_usable,
    a_suspended_session_refuses_other_requests_until_answered,
    a_decoupled_approval_is_polled_until_the_user_approved,
    the_decoupled_prompt_carries_the_banks_polling_rules,
    an_approval_on_the_other_device_is_found_by_the_next_poll,
    the_library_refuses_to_poll_beyond_the_banks_maximum,
    a_maximum_of_zero_polls_means_no_limit,
    the_tan_medium_is_named_in_the_prompt_and_in_the_request,
    the_order_reference_travels_with_the_challenge,
);

fn a_tan_challenge_carries_what_the_bank_sent_unaltered<F: Flavour>() {
    // "Challenge HHD_UC" is one opaque binary element [PINTAN D "Challenge
    // HHD_UC"]: the prompt carries it unaltered. A photoTAN image travels in
    // it in the de-facto container (u16 length + MIME type, u16 length +
    // image; docs/RESEARCH.md R 43), read with `MatrixCode`.
    let method = MockTanMethod::two_step(fixtures::tan_method(), "photoTAN")
        .challenge_text(CHALLENGE_TEXT)
        .image("image/png", b"\x89PNG not really");
    let (_bank, mut access) = session::<F>(Scenario::new().tan_method(method));

    let challenge = tan(access.execute(&fixtures::credentials(), transfer(1)));

    let prompt = challenge.prompt();
    assert_eq!(prompt.text(), CHALLENGE_TEXT);
    let element: &[u8] = b"\x00\x09image/png\x00\x0F\x89PNG not really";
    assert_eq!(prompt.hhd_uc(), Some(element), "the single element, unaltered");
    let image = MatrixCode::decode(prompt.hhd_uc().unwrap()).expect("the image from those same bytes");
    assert_eq!((image.mime_type(), image.image()), ("image/png", &b"\x89PNG not really"[..]));
    assert!(prompt.payee().is_none(), "no payee check at this bank");
}

fn a_chiptan_challenge_is_passed_on_unaltered_and_is_no_image<F: Flavour>() {
    // [PINTAN D "Challenge HHD_UC"]: flicker code data, not interpreted.
    let method = MockTanMethod::two_step(fixtures::tan_method(), "chipTAN").hhd_uc(&[0x0F, 0x04, 0x87, 0x11]);
    let (_bank, mut access) = session::<F>(Scenario::new().tan_method(method));

    let challenge = tan(access.execute(&fixtures::credentials(), transfer(1)));

    assert_eq!(challenge.prompt().hhd_uc(), Some(&[0x0F, 0x04, 0x87, 0x11][..]));
    assert_eq!(MatrixCode::decode(&[0x0F, 0x04, 0x87, 0x11]), None);
}

fn the_answered_tan_executes_the_order_once<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();

    let challenge = tan(access.execute(&credentials, transfer(1)));
    assert!(bank.ledger().executed().is_empty(), "nothing is executed before the TAN");
    let receipt = done(access.resume(&credentials, challenge.answer(fixtures::tan())));

    let executed = bank.ledger().executed().to_vec();
    assert_eq!(executed.len(), 1);
    assert_eq!(executed[0].transaction(), Transaction::CreditTransfer);
    assert_eq!(executed[0].account().as_str(), fixtures::IBAN);
    assert_eq!(executed[0].document(), fixtures::transfer_document(1250, "E2E-1").xml());
    assert_eq!(receipt.value().processing_reference(), Some(executed[0].order_id()));
    assert!(access.dialog_state() == DialogState::Open, "the session is open again");
}

fn a_wrong_tan_is_declined_and_the_session_stays_usable<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));

    let error = access.resume(&credentials, challenge.answer(fixtures::wrong_tan())).unwrap_err();

    // [Codes B.4] 9941 "TAN ungültig": a typed refusal of the TAN; the
    // order was not executed.
    let Error::WrongTan(refusal) = &error else { panic!("expected a wrong TAN, got {error:?}") };
    assert_eq!(refusal.problem(), TanProblem::Wrong);
    assert!(refusal.feedback().contains(ReturnCode::TAN_INVALID));
    assert_eq!(error.order_fate(), OrderFate::NotExecuted);
    assert_eq!(error.dialog(), DialogFate::Alive);
    assert!(bank.ledger().executed().is_empty());
    done(access.execute(&credentials, Accounts::all()));
}

fn a_suspended_session_refuses_other_requests_until_answered<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new());
    let credentials = fixtures::credentials();
    let challenge = tan(access.execute(&credentials, transfer(1)));
    assert!(access.dialog_state() != DialogState::Open && access.dialog_state() != DialogState::Closed);
    let sent = flow::messages(&bank);

    let error = access.execute(&credentials, Accounts::all()).unwrap_err();
    assert!(matches!(error, Error::Busy), "{error:?}");
    assert_eq!(flow::messages(&bank), sent);

    done(access.resume(&credentials, challenge.answer(fixtures::tan())));
    done(access.execute(&credentials, Accounts::all()));
}

fn a_decoupled_approval_is_polled_until_the_user_approved<F: Flavour>() {
    let method = decoupled_method().approve_after_polls(2).max_polls(Some(10));
    let (bank, mut access) = session::<F>(Scenario::new().tan_method(method));
    let credentials = fixtures::credentials();

    let mut challenge = decoupled(access.execute(&credentials, transfer(1)));
    let mut polls_left = Vec::new();
    loop {
        polls_left.push(challenge.prompt().polls_left());
        match access.resume(&credentials, challenge.poll()).unwrap() {
            Step::Done(_) => break,
            Step::Challenge(Challenge::Decoupled(next)) => challenge = next,
            Step::Challenge(other) => panic!("unexpected {other:?}"),
        }
    }

    assert_eq!(polls_left, [Some(10), Some(9), Some(8)], "the library counts the polls");
    assert_eq!(bank.ledger().status_requests(), 3);
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn the_decoupled_prompt_carries_the_banks_polling_rules<F: Flavour>() {
    let method = decoupled_method()
        .challenge_text(CHALLENGE_TEXT)
        .wait(Duration::from_secs(5))
        .wait_for_push()
        .automatic_polling(false);
    let (_bank, mut access) = session::<F>(Scenario::new().tan_method(method));

    let challenge = decoupled(access.execute(&fixtures::credentials(), transfer(1)));

    let prompt = challenge.prompt();
    assert_eq!(prompt.text(), CHALLENGE_TEXT);
    assert_eq!(prompt.wait(), Duration::from_secs(5));
    assert!(prompt.wait_for_push());
    assert!(!prompt.automatic_polling_allowed());
}

fn an_approval_on_the_other_device_is_found_by_the_next_poll<F: Flavour>() {
    let method = decoupled_method().approve_after_polls(100).max_polls(None);
    let (bank, mut access) = session::<F>(Scenario::new().tan_method(method));
    let credentials = fixtures::credentials();
    let challenge = decoupled(access.execute(&credentials, transfer(1)));

    bank.approve();
    done(access.resume(&credentials, challenge.poll()));

    assert_eq!(bank.ledger().executed().len(), 1);
}

fn the_library_refuses_to_poll_beyond_the_banks_maximum<F: Flavour>() {
    let method = decoupled_method().approve_after_polls(5).max_polls(Some(2));
    let (bank, mut access) = session::<F>(Scenario::new().tan_method(method));
    let credentials = fixtures::credentials();
    let mut challenge = decoupled(access.execute(&credentials, transfer(1)));
    for _ in 0..2 {
        challenge = decoupled(access.resume(&credentials, challenge.poll()));
    }
    assert_eq!(challenge.prompt().polls_left(), Some(0));

    // A third request could count as a wrong TAN [PINTAN B.4.2.2]: it is
    // not sent, and the challenge comes back: the user can still
    // cancel it, which leaves the order in doubt.
    let again = flow::challenge(access.resume(&credentials, challenge.poll()));

    let Some(Error::Limit(limit)) = again.not_sent() else { panic!("the limit says why: {:?}", again.not_sent()) };
    assert_eq!(limit.kind(), LimitKind::Polls);
    assert_eq!(bank.ledger().status_requests(), 2);
    assert_eq!(access.dialog_state(), DialogState::Suspended);
    let error = access.resume(&credentials, again.cancel()).unwrap_err();
    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    assert_eq!(access.dialog_state(), DialogState::Open);
    assert_eq!(access.orders_in_doubt().len(), 1, "the user may have approved");
}

fn a_maximum_of_zero_polls_means_no_limit<F: Flavour>() {
    // [PINTAN D "Maximale Anzahl Statusabfragen Decoupled"]: "Ist das Feld
    // mit 0 belegt, können unendlich viele Abfragen getätigt werden".
    let method = decoupled_method().approve_after_polls(3).max_polls(Some(0));
    let (bank, mut access) = session::<F>(Scenario::new().tan_method(method));
    let credentials = fixtures::credentials();

    let mut challenge = decoupled(access.execute(&credentials, transfer(1)));
    let mut polls_left = Vec::new();
    loop {
        polls_left.push(challenge.prompt().polls_left());
        match access.resume(&credentials, challenge.poll()).unwrap() {
            Step::Done(_) => break,
            Step::Challenge(Challenge::Decoupled(next)) => challenge = next,
            Step::Challenge(other) => panic!("unexpected {other:?}"),
        }
    }

    assert_eq!(polls_left, [None; 4], "no limit, so the prompt names none");
    assert_eq!(bank.ledger().status_requests(), 4);
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn the_tan_medium_is_named_in_the_prompt_and_in_the_request<F: Flavour>() {
    let scenario = Scenario::new()
        .tan_method(MockTanMethod::two_step(fixtures::tan_method(), "mobileTAN").medium_required())
        .tan_media(vec![MockTanMedium::active(fixtures::tan_medium())]);
    let (bank, mut access) = session::<F>(scenario);
    assert_eq!(access.state().selected_tan_medium(), Some(&fixtures::tan_medium()));

    let challenge = tan(access.execute(&fixtures::credentials(), transfer(1)));

    assert_eq!(challenge.prompt().medium(), Some(fixtures::TAN_MEDIUM));
    assert!(bank.ledger().tan_media_named().contains(&fixtures::tan_medium()));
}

fn the_order_reference_travels_with_the_challenge<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new());

    let challenge = flow::challenge(access.execute(&fixtures::credentials(), transfer(7)));

    assert_eq!(challenge.reference(), Some(&fixtures::order_ref(7)));
    let copy = Challenge::<kontofux_fints::op::CreditTransfer>::from_bytes(&challenge.to_bytes()).unwrap();
    assert_eq!(copy.reference(), Some(&fixtures::order_ref(7)), "also in the stored form");
}
