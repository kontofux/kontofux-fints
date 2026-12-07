//! What real banks do that the standard leaves open or that contradicts
//! their own parameter data, and what the library does about it
//! (docs/GUIDE.md "Bank specifics"): one-step banks, banks
//! without 3920, 9391, 9075 against `HIPINS`, bank messages, UPD usage,
//! stale parameter data, and the compatibility rules.

use kontofux_fints::Error;
use kontofux_fints::compat::{Match, Quirk, QuirkRule, QuirkTable};
use kontofux_fints::error::{NotOffered, Remedy};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{Accounts, Balance};
use kontofux_fints::setup::Setup;
use kontofux_fints::state::{AccessState, Availability, Service, TanNeed};
use kontofux_fints::store::MemoryStore;
use kontofux_fints::types::{BankCode, SegmentId, TanMethodId};
use kontofux_fints_testkit::bank::{
    At, MockAccount, MockBalance, MockBank, MockTanMedium, MockTanMethod, PayeeOutcome, Reshape, Sca, Scenario, Target,
    Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, fresh, ready, session, set_up};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_bank_without_strong_authentication_is_used_in_the_one_step_procedure,
    without_3920_a_method_of_the_bank_parameters_can_be_chosen,
    code_9391_forgets_the_system_id_and_asks_for_a_synchronisation,
    code_9955_at_the_login_forgets_the_tan_medium_and_asks_for_a_choice,
    code_9076_asks_for_fresh_parameters_with_the_payee_check,
    code_9076_for_the_whole_message_asks_for_fresh_parameters_too,
    a_tan_medium_name_with_an_umlaut_is_sent_in_iso_8859_1,
    a_read_refused_with_9075_against_hipins_is_sent_again_with_hktan_and_learned,
    an_order_refused_with_9075_is_never_sent_again_but_the_next_carries_hktan,
    the_built_in_rule_sends_hktan_with_consorsbank_reads_at_once,
    bank_messages_of_the_login_reach_the_application,
    transactions_the_upd_leave_open_are_left_to_the_bank,
    parameters_older_than_the_maximum_age_are_asked_for_again,
    a_requested_refresh_asks_for_the_parameters_once,
    a_rule_against_anonymous_dialogs_refuses_one_before_sending,
    a_rule_to_skip_the_payee_check_sends_the_order_without_it,
    capabilities_answer_in_banking_terms,
);

const HKSAL: SegmentId = SegmentId::from_static("HKSAL");

fn balance() -> Balance {
    Balance::of(fixtures::account())
}

/// A bank with a balance for the test account.
fn with_balance(scenario: Scenario) -> Scenario {
    scenario.balance(MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2)))
}

/// An access of `bank` with `setup` instead of the bank's own.
fn with_setup<F: Flavour>(bank: &MockBank, setup: Setup) -> F::Access<MemoryStore> {
    F::build(setup, bank, AccessState::new())
}

fn setup_with(rule: QuirkRule) -> Setup {
    Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .quirks(QuirkTable::builtin().with(rule))
        .build()
        .unwrap()
}

fn a_bank_without_strong_authentication_is_used_in_the_one_step_procedure<F: Flavour>() {
    // [PINTAN B.4.3.1] without HITANS >= 6 the bank offers no strong
    // authentication over FinTS; ING reads with the PIN alone.
    let bank = MockBank::new(with_balance(Scenario::new().without_strong_authentication()));
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();

    done(access.synchronize(&credentials));
    assert!(access.state().uses_one_step());
    assert!(access.state().tan_methods().is_empty());
    done(access.open(&credentials));
    done(access.execute(&credentials, balance()));

    let ledger = bank.ledger();
    assert!(ledger.messages().iter().all(|message| !message.contains("HKTAN")), "no HKTAN in any message");
    assert!(ledger.tan_methods_used().iter().all(|method| *method == TanMethodId::ONE_STEP));
}

fn without_3920_a_method_of_the_bank_parameters_can_be_chosen<F: Flavour>() {
    // A bank that refuses the one-step dialog and never
    // names the allowed methods; the user chooses from the BPD.
    let scenario = Scenario::new().login_sca(Sca::Required).announce_tan_methods(false);
    let bank = MockBank::new(scenario);
    let mut access = fresh::<F>(&bank);

    access.fetch_bank_parameters().unwrap();
    let offered = access.state().tan_methods().to_vec();
    assert_eq!(offered.len(), 1);
    assert!(!offered[0].is_confirmed(), "described in the BPD, not confirmed by 3920");
    access.select_tan_method(offered[0].id()).unwrap();
    set_up(&mut access);
    flow::login(&mut access);

    assert!(access.state().system_id().is_some());
    assert_eq!(done(access.execute(&fixtures::credentials(), Accounts::all())).value().len(), 1);
}

fn code_9391_forgets_the_system_id_and_asks_for_a_synchronisation<F: Flavour>() {
    // [Codes B.4] 9391 "Neue Kundensystem-ID holen" (Sparkassen since
    // 2024-10-07).
    let hkidn = Target::Segment(SegmentId::from_static("HKIDN"));
    let refusal =
        [Reshape::MessageCode(ReturnCode::DIALOG_ABORTED), Reshape::add(hkidn, ReturnCode::NEW_SYSTEM_ID_REQUIRED)];
    let bank = MockBank::new(Scenario::new().reshape(At::Login, refusal));
    let mut access = ready::<F>(&bank);
    let credentials = fixtures::credentials();

    let error = access.open(&credentials).unwrap_err();

    assert_eq!(error.remedy(), Remedy::Resynchronize, "{error:?}");
    assert!(access.state().system_id().is_none(), "the refused system id is forgotten");
    assert!(matches!(access.open(&credentials), Err(Error::Setup(_))));
    done(access.synchronize(&credentials));
    done(access.open(&credentials));
}

/// A scenario whose TAN method needs a medium, as pushTAN at Sparkassen
/// ("Bezeichnung des TAN-Mediums erforderlich" 2 in `HITANS`).
fn medium_required(media: Vec<MockTanMedium>) -> Scenario {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "pushTAN").medium_required();
    Scenario::new().tan_method(method).tan_media(media)
}

fn code_9955_at_the_login_forgets_the_tan_medium_and_asks_for_a_choice<F: Flavour>() {
    // Sparkassen answer a medium name they do not know in the HKTAN of the
    // login with 9050, 9800 and 9955 "Die Gerätebezeichnung ist unbekannt"
    // on HKVVB (haben PR #1583, 2026-11-20; hbci4java #92, 2025-03); [Codes
    // B.4] 9955 "Ein-Schritt-TAN-Verfahren nicht zugelassen". Either way
    // the user must choose again.
    let hkvvb = Target::Segment(SegmentId::from_static("HKVVB"));
    let refusal =
        [Reshape::MessageCode(ReturnCode::DIALOG_ABORTED), Reshape::add(hkvvb, ReturnCode::TAN_METHOD_REFUSED)];
    let media = vec![MockTanMedium::active(fixtures::tan_medium())];
    let bank = MockBank::new(medium_required(media).reshape(At::Login, refusal));
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();
    done(access.synchronize(&credentials));
    access.select_tan_medium(fixtures::tan_medium()).unwrap();

    let error = access.open(&credentials).unwrap_err();

    assert_eq!(error.remedy(), Remedy::ChooseTanMethod, "{error:?}");
    assert!(access.state().tan_medium_required(), "the refused medium is forgotten");
    access.select_tan_medium(fixtures::tan_medium()).unwrap();
    done(access.open(&credentials));
}

fn code_9076_asks_for_fresh_parameters_with_the_payee_check<F: Flavour>() {
    // Sparkassen refuse a transfer without HKVPP with 9050 and 9076
    // "Namensabgleich erforderlich. Bitte Software-Update prüfen."
    // (phpFinTS #477, 2025-10-06; #510, 2025-11-03): parameter data from
    // before the bank offered `HIVPPS` (VOP B; Codes B.4 9076).
    let hkccs = Target::Segment(SegmentId::from_static("HKCCS"));
    let refusal = [
        Reshape::MessageCode(ReturnCode::PARTLY_FAULTY),
        Reshape::Clear(hkccs),
        Reshape::Clear(Target::Segment(SegmentId::from_static("HKTAN"))),
        Reshape::Omit(SegmentId::from_static("HITAN")),
        Reshape::add(hkccs, ReturnCode::PAYEE_CHECK_REQUIRED),
    ];
    let (_bank, mut access) =
        session::<F>(Scenario::new().reshape(At::Transaction(Transaction::CreditTransfer), refusal));

    let error = access.execute(&fixtures::credentials(), flow::transfer(1)).unwrap_err();

    assert!(matches!(error, Error::Rejected(_)), "{error:?}");
    assert_eq!(error.remedy(), Remedy::Resynchronize);
    assert!(access.state().parameters_age().refresh_requested(), "the next login fetches the parameters");
}

fn code_9076_for_the_whole_message_asks_for_fresh_parameters_too<F: Flavour>() {
    // [Codes B.4] lists "Nachricht" as a reference of 9076: refused as a
    // whole, the message still says the parameter data are out of date,
    // or the resynchronisation would loop.
    let refusal = [
        Reshape::Clear(Target::Segment(SegmentId::from_static("HKCCS"))),
        Reshape::Clear(Target::Segment(SegmentId::from_static("HKTAN"))),
        Reshape::Omit(SegmentId::from_static("HITAN")),
        Reshape::MessageCode(ReturnCode::PAYEE_CHECK_REQUIRED),
    ];
    let (_bank, mut access) =
        session::<F>(Scenario::new().reshape(At::Transaction(Transaction::CreditTransfer), refusal));

    let error = access.execute(&fixtures::credentials(), flow::transfer(1)).unwrap_err();

    assert_eq!(error.remedy(), Remedy::Resynchronize, "{error:?}");
    assert!(access.state().parameters_age().refresh_requested(), "the next login fetches the parameters");
}

fn a_tan_medium_name_with_an_umlaut_is_sent_in_iso_8859_1<F: Flavour>() {
    // Sparkassen accept "Alle Geräte" only in ISO 8859-1 (hbci4java #92,
    // 2025-03; python-fints #173, 2024-10); [Formals B.1] the character
    // set of FinTS.
    let all = kontofux_fints::types::TanMediumName::new("Alle Geräte").unwrap();
    let bank = MockBank::new(medium_required(vec![MockTanMedium::active(all.clone())]));
    let mut access = fresh::<F>(&bank);
    let credentials = fixtures::credentials();
    done(access.synchronize(&credentials));
    access.select_tan_medium(all).unwrap();

    done(access.open(&credentials));

    let ledger = bank.ledger();
    let hktan = ledger.sent("HKTAN");
    let latin1 = b"Alle Ger\xe4te";
    assert!(hktan.iter().any(|hktan| hktan.windows(latin1.len()).any(|window| window == latin1)), "{hktan:?}");
}

fn a_read_refused_with_9075_against_hipins_is_sent_again_with_hktan_and_learned<F: Flavour>() {
    // HIPINS exempts HKSAL, the bank wants HKTAN after all.
    let scenario = Scenario::new().sca(Transaction::Balance, Sca::Exempt).hipins_without_tan(Transaction::Balance);
    let (bank, mut access) = session::<F>(with_balance(scenario));
    let credentials = fixtures::credentials();

    done(access.execute(&credentials, balance()));
    assert_eq!(bank.ledger().submissions(Transaction::Balance), 2, "sent once more, with HKTAN");
    assert!(access.state().observed().refused_without_authorisation(HKSAL));

    done(access.execute(&credentials, balance()));
    let ledger = bank.ledger();
    assert_eq!(ledger.submissions(Transaction::Balance), 3, "learned: HKTAN at once");
    assert!(ledger.messages().last().is_some_and(|message| message.contains("HKSAL") && message.contains("HKTAN")));
}

fn an_order_refused_with_9075_is_never_sent_again_but_the_next_carries_hktan<F: Flavour>() {
    let scenario = Scenario::new().hipins_without_tan(Transaction::CreditTransfer);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let error = access.execute(&credentials, flow::transfer(1)).unwrap_err();
    assert!(matches!(error, Error::Rejected(_)), "{error:?}");
    assert_eq!(bank.ledger().submissions(Transaction::CreditTransfer), 1, "an order is never sent twice on its own");

    let next = access.execute(&credentials, flow::transfer(2));
    assert!(matches!(next, Ok(kontofux_fints::sca::Step::Challenge(_))), "with HKTAN: a challenge, {next:?}");
}

fn the_built_in_rule_sends_hktan_with_consorsbank_reads_at_once<F: Flavour>() {
    let consorsbank = BankCode::germany("76030080").unwrap();
    let scenario = Scenario::new()
        .bank(consorsbank)
        .sca(Transaction::Balance, Sca::Exempt)
        .hipins_without_tan(Transaction::Balance);
    let (bank, mut access) = session::<F>(with_balance(scenario));

    let reply = done(access.execute(&fixtures::credentials(), balance()));

    assert_eq!(bank.ledger().submissions(Transaction::Balance), 1);
    assert!(reply.quirks().contains(&Quirk::AuthoriseAlways { segment: HKSAL }));
}

fn bank_messages_of_the_login_reach_the_application<F: Flavour>() {
    // [Formals C.3.2.5] HIKIM.
    let text = "Das Verfahren smsTAN endet am 31.12.2026.";
    let bank = MockBank::new(Scenario::new().bank_message("Hinweis", text));
    let mut access = ready::<F>(&bank);

    let opening = done(access.open(&fixtures::credentials()));

    assert_eq!(opening.bank_messages().len(), 1);
    assert_eq!((opening.bank_messages()[0].subject(), opening.bank_messages()[0].text()), ("Hinweis", text));
}

fn transactions_the_upd_leave_open_are_left_to_the_bank<F: Flavour>() {
    // [Formals E.2] "UPD-Verwendung" 1: "Diese Prüfung kann nur online vom
    // Kreditinstitutssystem vorgenommen werden".
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(Transaction::Balance);
    let scenario = Scenario::new().accounts(vec![account]).upd_lists_all(false);
    let (bank, mut access) = session::<F>(with_balance(scenario));
    let known = access.state().user().unwrap().accounts()[0].clone();
    assert_eq!(access.state().capabilities().service(Service::Balance, Some(&known)), Availability::BankDecides);

    done(access.execute(&fixtures::credentials(), balance()));

    assert_eq!(bank.ledger().submissions(Transaction::Balance), 1, "sent: the bank decides");
}

fn parameters_older_than_the_maximum_age_are_asked_for_again<F: Flavour>() {
    // HKVVB announces version 0 once the BPD are too old; the
    // bank then sends them (3050).
    let bank = MockBank::new(Scenario::new());
    let setup = Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .max_parameter_age_days(0)
        .build()
        .unwrap();
    let mut stale = with_setup::<F>(&bank, setup);
    set_up(&mut stale);
    let mut fresh_access = ready::<F>(&bank);

    let refreshed = done(stale.open(&fixtures::credentials()));
    let kept = done(fresh_access.open(&fixtures::credentials()));

    assert!(refreshed.feedback().contains(ReturnCode::NOT_CURRENT), "{:?}", refreshed.feedback());
    assert!(!kept.feedback().contains(ReturnCode::NOT_CURRENT), "within the maximum age nothing is asked for");
}

fn a_requested_refresh_asks_for_the_parameters_once<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let mut access = ready::<F>(&bank);
    let credentials = fixtures::credentials();

    access.refresh_parameters();
    assert!(access.state().parameters_age().refresh_requested());
    let refreshed = done(access.open(&credentials));
    access.end(&credentials).unwrap();
    let again = done(access.open(&credentials));

    assert!(refreshed.feedback().contains(ReturnCode::NOT_CURRENT));
    assert!(!access.state().parameters_age().refresh_requested());
    assert!(!again.feedback().contains(ReturnCode::NOT_CURRENT));
}

fn a_rule_against_anonymous_dialogs_refuses_one_before_sending<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let rule = QuirkRule::new(Match::Bank(fixtures::bank_code()), vec![Quirk::NoAnonymousDialog], "test");
    let mut access = with_setup::<F>(&bank, setup_with(rule));

    let error = access.fetch_bank_parameters().unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::AnonymousDialog)), "{error:?}");
    assert!(bank.ledger().messages().is_empty(), "nothing was sent");
}

fn a_rule_to_skip_the_payee_check_sends_the_order_without_it<F: Flavour>() {
    let bank = MockBank::new(Scenario::new().payee_check(PayeeOutcome::Match));
    let rule = QuirkRule::new(Match::Bank(fixtures::bank_code()), vec![Quirk::SkipPayeeCheck], "test");
    let mut access = with_setup::<F>(&bank, setup_with(rule));
    set_up(&mut access);
    flow::login(&mut access);

    let _ = flow::run(&mut access, flow::transfer(1));

    assert!(bank.ledger().messages().iter().all(|message| !message.contains("HKVPP")));
}

fn capabilities_answer_in_banking_terms<F: Flavour>() {
    let bank = MockBank::new(Scenario::new());
    let access = ready::<F>(&bank);
    let capabilities = access.state().capabilities();

    assert_eq!(capabilities.service(Service::Balance, None), Availability::Offered { tan: TanNeed::NotRequired });
    assert_eq!(capabilities.service(Service::Transfer, None), Availability::Offered { tan: TanNeed::Required });
    assert_eq!(capabilities.payee_verification(), Availability::NotOffered);
    assert_eq!(AccessState::new().capabilities().service(Service::Balance, None), Availability::NotOffered);
    assert!(capabilities.parameters_age().bank_received().is_some());
}
