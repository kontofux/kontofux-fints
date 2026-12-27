//! Transfers to the accounts the bank keeps as recipients ("SEPA-Übertrag",
//! `HKCUB`, `HKCUM`) [Messages C.10.2.8.2]: what the bank offers, the list
//! with its pages, and a transfer that moves money exactly once, with or
//! without a TAN.

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::{DoubtReason, EncodeError, NotOffered, ProtocolError};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{InternalTransfer, OperationKind, RecipientAccount, RecipientAccounts, RequestedExecution};
use kontofux_fints::sca::Step;
use kontofux_fints::state::{Availability, SepaOrder, Service, TanNeed};
use kontofux_fints::transport::Delivery;
use kontofux_fints_testkit::bank::{
    At, Fault, MockAccount, MockRecipientAccount, PayeeOutcome, Reshape, Sca, Scenario, Target, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, answer, done, run, session};
use crate::support::{Driver, Flavour};

const LIST: Transaction = Transaction::RecipientAccounts;
const TRANSFER: Transaction = Transaction::InternalTransfer;

/// A bank that keeps the test payee and the user's second account as
/// recipients.
fn keeping() -> Scenario {
    let recipient = |iban, name| MockRecipientAccount::new(fixtures::iban(fixtures::IBAN), fixtures::iban(iban), name);
    Scenario::new()
        .recipient_account(recipient(fixtures::PAYEE_IBAN, fixtures::PAYEE))
        .recipient_account(recipient(fixtures::SECOND_IBAN, fixtures::HOLDER).product_name("Tagesgeld"))
}

fn transfer() -> InternalTransfer {
    InternalTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "SAVE-1"))
        .with_reference(fixtures::order_ref(1))
}

fn ibans(accounts: &[RecipientAccount]) -> Vec<&str> {
    accounts.iter().filter_map(|account| account.account().iban()).map(|iban| iban.as_str()).collect()
}

both_drivers!(
    the_recipients_are_listed_with_their_names_across_pages,
    an_account_without_recipients_has_an_empty_list,
    without_tan_the_list_never_reaches_the_user,
    a_transfer_without_a_tan_is_executed_once,
    a_transfer_the_bank_exempts_is_executed_once,
    a_transfer_with_a_tan_is_executed_once,
    an_account_the_bank_does_not_keep_is_refused_by_the_bank,
    a_lost_answer_leaves_the_transfer_in_doubt_and_is_never_repeated,
    a_bank_that_demands_a_tan_after_all_declines_and_is_not_asked_again,
    an_answer_without_a_code_for_the_transfer_is_in_doubt,
    a_document_with_an_execution_date_or_two_transfers_is_not_sent,
    a_bank_without_the_list_offers_no_transfer,
    an_account_without_the_right_offers_no_transfer,
    the_transaction_s_own_schemas_win_over_the_general_ones,
    no_payee_check_where_the_bank_does_not_ask_for_one,
    a_payee_check_is_confirmed_with_the_identical_transfer_also_without_a_tan,
    a_payee_check_nobody_can_place_leaves_a_transfer_without_a_tan_in_doubt,
    a_success_of_the_message_is_the_transfer_s_once_the_payee_check_is_settled,
    a_waived_tan_does_not_accept_a_transfer_held_for_its_payee_check,
    an_answer_with_neither_accounts_nor_3010_is_no_empty_list,
);

fn the_recipients_are_listed_with_their_names_across_pages<F: Flavour>() {
    let (bank, mut access) = session::<F>(keeping().entries_per_page(LIST, 1));
    let credentials = fixtures::credentials();
    let mut listed = Vec::new();
    let mut pages = access.pages(&credentials, RecipientAccounts::of(fixtures::account()));
    while let Some(page) = <F::Access<_> as Driver>::next_page(&mut pages) {
        listed.extend(done(page).into_value());
    }
    drop(pages);

    assert_eq!(ibans(&listed), [fixtures::PAYEE_IBAN, fixtures::SECOND_IBAN]);
    assert_eq!((listed[0].name(), listed[0].product_name()), (Some(fixtures::PAYEE), None));
    assert_eq!((listed[1].name(), listed[1].product_name()), (Some(fixtures::HOLDER), Some("Tagesgeld")));
    assert_eq!(bank.ledger().submissions(LIST), 2);
    let shown = format!("{listed:?}");
    assert!(!shown.contains(fixtures::PAYEE) && !shown.contains(fixtures::PAYEE_IBAN), "{shown}");
}

fn an_account_without_recipients_has_an_empty_list<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new());

    let reply = done(access.execute(&fixtures::credentials(), RecipientAccounts::of(fixtures::account())));

    assert!(reply.value().is_empty() && reply.feedback().contains(ReturnCode::NO_ENTRIES));
}

fn without_tan_the_list_never_reaches_the_user<F: Flavour>() {
    let (bank, mut access) = session::<F>(keeping().sca(LIST, Sca::Required));
    let sent = flow::messages(&bank);

    let request = RecipientAccounts::of(fixtures::account()).without_tan();
    let error = access.execute(&fixtures::credentials(), request).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::AuthenticationRequired { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), sent, "nothing was sent");
}

fn a_transfer_without_a_tan_is_executed_once<F: Flavour>() {
    // "TAN erforderlich" N in HIPINS: the order goes out without HKTAN.
    let (bank, mut access) = session::<F>(keeping().sca(TRANSFER, Sca::NotRequired));
    let need = access.state().capabilities().service(Service::InternalTransfer, None);
    assert_eq!(need, Availability::Offered { tan: TanNeed::NotRequired });

    let receipt = done(access.execute(&fixtures::credentials(), transfer()));

    let ledger = bank.ledger();
    assert_eq!(ledger.executed().len(), 1);
    assert_eq!(ledger.executed()[0].transaction(), TRANSFER);
    assert_eq!(receipt.value().processing_reference(), Some(ledger.executed()[0].order_id()));
    assert!(!ledger.messages().last().unwrap().contains("HKTAN"));
    let accepted = access.accepted_orders();
    assert_eq!(accepted.len(), 1, "recorded like every order");
    assert_eq!(accepted[0].order().kind(), OperationKind::InternalTransfer);
    assert_eq!(accepted[0].reference(), Some(&fixtures::order_ref(1)));
}

fn a_transfer_the_bank_exempts_is_executed_once<F: Flavour>() {
    // [PINTAN B.4.3.3 (A)] HIPINS asks for HKTAN, the bank waives the TAN
    // with 3076.
    let (bank, mut access) = session::<F>(keeping().sca(TRANSFER, Sca::Exempt));

    let receipt = done(access.execute(&fixtures::credentials(), transfer()));

    assert!(receipt.feedback().contains(ReturnCode::new(3076).unwrap()));
    assert!(bank.ledger().messages().last().unwrap().contains("HKTAN"));
    assert_eq!(bank.ledger().executed().len(), 1);
}

fn a_transfer_with_a_tan_is_executed_once<F: Flavour>() {
    let (bank, mut access) = session::<F>(keeping());

    let challenge = flow::challenge(access.execute(&fixtures::credentials(), transfer()));
    assert_eq!(bank.ledger().executed().len(), 0, "nothing before the TAN");
    assert_eq!(challenge.reference(), Some(&fixtures::order_ref(1)));
    done(access.resume(&fixtures::credentials(), answer(challenge)));

    assert_eq!(bank.ledger().executed().len(), 1);
}

fn an_account_the_bank_does_not_keep_is_refused_by_the_bank<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().sca(TRANSFER, Sca::NotRequired));

    let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

    assert!(matches!(&error, Error::Rejected(_)), "{error:?}");
    assert!(bank.ledger().executed().is_empty() && access.orders_in_doubt().is_empty());
}

fn a_lost_answer_leaves_the_transfer_in_doubt_and_is_never_repeated<F: Flavour>() {
    let fault = Fault::ConnectionLost(Delivery::Unknown);
    let scenario = keeping().sca(TRANSFER, Sca::NotRequired).fault(At::Transaction(TRANSFER), fault);
    let (bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(doubt) if doubt.reason() == DoubtReason::NoAnswer), "{error:?}");
    assert_eq!(bank.ledger().submissions(TRANSFER), 1, "sent once");
    assert_eq!(bank.ledger().executed().len(), 1, "and, unknown to the user, executed");
    let doubts = access.orders_in_doubt();
    assert_eq!(doubts.len(), 1);
    assert_eq!(doubts[0].reference(), Some(&fixtures::order_ref(1)));
}

fn a_bank_that_demands_a_tan_after_all_declines_and_is_not_asked_again<F: Flavour>() {
    // HIPINS says no TAN, the bank answers 9075: declined. A read would go
    // out once more with HKTAN; an order only when the user submits again.
    let scenario = keeping().sca(TRANSFER, Sca::Required).hipins_without_tan(TRANSFER);
    let (bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

    assert!(matches!(&error, Error::Rejected(_)), "{error:?}");
    assert_eq!(bank.ledger().submissions(TRANSFER), 1);
    assert!(access.orders_in_doubt().is_empty() && access.dialog_state() == DialogState::Open);
    let again = access.execute(&fixtures::credentials(), transfer()).unwrap();
    assert!(matches!(again, Step::Challenge(_)), "the user's next attempt carries HKTAN");
}

fn an_answer_without_a_code_for_the_transfer_is_in_doubt<F: Flavour>() {
    let scenario = keeping().sca(TRANSFER, Sca::NotRequired).fault(At::Transaction(TRANSFER), Fault::WithoutOrderCodes);
    let (bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(_)), "acceptance is never the fall-through: {error:?}");
    assert_eq!(bank.ledger().submissions(TRANSFER), 1);
}

fn a_document_with_an_execution_date_or_two_transfers_is_not_sent<F: Flavour>() {
    // [Messages C.10.2.8.2.2] `<ReqdExctnDt>` 1999-01-01, else 9150.
    let (bank, mut access) = session::<F>(keeping());
    let sent = flow::messages(&bank);
    let dated = fixtures::transfer_document(1250, "SAVE-1")
        .with_requested_execution(RequestedExecution::On(fixtures::date(2, 1)));
    let two = fixtures::transfer_document(1250, "SAVE-1").with_transactions(2);

    for (document, expected) in [(dated, "execution_date"), (two, "transactions")] {
        let op = InternalTransfer::new(fixtures::account(), document);
        let error = access.execute(&fixtures::credentials(), op).unwrap_err();
        assert!(
            matches!(&error, Error::Invalid(EncodeError::Inconsistent { field }) if *field == expected),
            "{error:?}"
        );
    }
    assert_eq!(flow::messages(&bank), sent);
}

fn a_bank_without_the_list_offers_no_transfer<F: Flavour>() {
    // "verpflichtend, wenn der Geschäftsvorfall „SEPA-Übertrag“ angeboten
    // wird": without the list the condition of a transfer cannot be met.
    for missing in [LIST, TRANSFER] {
        let (bank, mut access) = session::<F>(keeping().not_offered(missing));
        let sent = flow::messages(&bank);

        let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

        let id = missing.segment();
        assert!(
            matches!(&error, Error::NotOffered(NotOffered::Transaction { segment }) if *segment == id),
            "{error:?}"
        );
        assert_eq!(flow::messages(&bank), sent);
        let service = access.state().capabilities().service(Service::InternalTransfer, None);
        assert_eq!(service, Availability::NotOffered);
    }
}

fn an_account_without_the_right_offers_no_transfer<F: Flavour>() {
    for forbidden in [LIST, TRANSFER] {
        let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(forbidden);
        let (_bank, access) = session::<F>(keeping().accounts(vec![account]));
        let (state, known) = (access.state(), access.state().user().unwrap().accounts()[0].clone());
        let service = |account| state.capabilities().service(Service::InternalTransfer, account);
        assert_eq!(service(Some(&known)), Availability::NotOffered, "{forbidden:?}");
        assert_eq!(service(None), Availability::Offered { tan: TanNeed::Required }, "the bank has it");
    }
}

fn the_transaction_s_own_schemas_win_over_the_general_ones<F: Flavour>() {
    // [Messages D "Unterstützte SEPA-Datenformate"] of HICUMS.
    let own = kontofux_fints::types::SepaDescriptor::new("sepade:xsd:pain.001.001.09.xsd").unwrap();
    let scenario = keeping().sca(TRANSFER, Sca::NotRequired).transaction_formats(TRANSFER, vec![own.clone()]);
    let (bank, mut access) = session::<F>(scenario);
    assert_eq!(access.state().capabilities().sepa_schemas(SepaOrder::InternalTransfer), [own]);

    done(access.execute(&fixtures::credentials(), transfer()));

    let ledger = bank.ledger();
    let sent = String::from_utf8_lossy(ledger.sent("HKCUM")[0]).into_owned();
    assert!(sent.contains("+sepade?:xsd?:pain.001.001.09.xsd+"), "the bank's spelling: {sent}");
}

fn no_payee_check_where_the_bank_does_not_ask_for_one<F: Flavour>() {
    // [VOP C.10.7.1.1] the orders of HIVPPS need a check: the credit
    // transfers here, not HKCUM.
    let (bank, mut access) = session::<F>(keeping().payee_check(PayeeOutcome::NoMatch));

    flow::run(&mut access, transfer()).unwrap();

    assert_eq!((bank.ledger().payee_checks(), bank.ledger().executed().len()), (0, 1));
}

fn a_payee_check_is_confirmed_with_the_identical_transfer_also_without_a_tan<F: Flavour>() {
    // [VOP E.8.1 (4)] the order is sent again unchanged with HKVPA; for a
    // transfer the bank needs no TAN for, both messages go without HKTAN.
    for (sca, hktan) in [(Sca::NotRequired, false), (Sca::Required, true)] {
        let scenario = keeping().payee_check(PayeeOutcome::NoMatch).internal_payee_check(true).sca(TRANSFER, sca);
        let (bank, mut access) = session::<F>(scenario);
        let credentials = fixtures::credentials();

        let check = flow::payee(access.execute(&credentials, transfer()));
        assert!(bank.ledger().executed().is_empty(), "nothing before the user confirmed");
        let step = access.resume(&credentials, check.confirm()).unwrap();
        flow::complete(&mut access, step).unwrap();

        let ledger = bank.ledger();
        assert_eq!((ledger.payee_checks(), ledger.payee_confirmations(), ledger.executed().len()), (1, 1, 1));
        assert!(ledger.executed()[0].payee_confirmed());
        let sent: Vec<_> = ledger.messages().iter().filter(|message| message.contains("HKCUM")).collect();
        assert_eq!(sent.len(), 2);
        let body = |index: usize| sent[index].segment("HKCUM").unwrap().splitn(2, |byte| *byte == b'+').nth(1).unwrap();
        assert_eq!(body(0), body(1), "the identical order");
        assert!(sent.iter().all(|message| message.contains("HKTAN") == hktan));
        assert!(sent[0].contains("HKVPP") && sent[1].contains("HKVPA"));
        assert_eq!(access.accepted_orders().len(), 1);
    }
}

fn a_payee_check_nobody_can_place_leaves_a_transfer_without_a_tan_in_doubt<F: Flavour>() {
    // The bank holds the transfer, but its 3090 is missing: neither an
    // acceptance nor a request to confirm. Never "accepted", and never sent
    // again.
    let code = ReturnCode::new(3090).unwrap();
    let scenario = keeping()
        .payee_check(PayeeOutcome::NoMatch)
        .internal_payee_check(true)
        .sca(TRANSFER, Sca::NotRequired)
        .reshape(At::Transaction(TRANSFER), [Reshape::Remove(code)]);
    let (bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(_)), "{error:?}");
    assert_eq!((bank.ledger().submissions(TRANSFER), bank.ledger().executed().len()), (1, 0));
}

fn a_success_of_the_message_is_the_transfer_s_once_the_payee_check_is_settled<F: Flavour>() {
    // [Formals B.7.5.2] an error-free message needs no code per segment: a
    // doubt here would make the user pay twice. The payee matches (0025 and
    // 3091), or the message is the confirmation (HKVPA).
    let transfer_codes = Reshape::Clear(Target::Segment(TRANSFER.segment()));
    for (outcome, submissions) in [(PayeeOutcome::Match, 1), (PayeeOutcome::NoMatch, 2)] {
        let scenario = keeping()
            .payee_check(outcome.clone())
            .internal_payee_check(true)
            .sca(TRANSFER, Sca::NotRequired)
            .reshape(At::Transaction(TRANSFER), [transfer_codes.clone()]);
        let (bank, mut access) = session::<F>(scenario);

        run(&mut access, transfer()).unwrap_or_else(|error| panic!("{outcome:?}: {error:?}"));

        let ledger = bank.ledger();
        assert_eq!((ledger.submissions(TRANSFER), ledger.executed().len()), (submissions, 1), "{outcome:?}");
        assert!(ledger.messages().iter().all(|message| !message.contains("HKCUM") || !message.contains("HKTAN")));
        assert!(access.orders_in_doubt().is_empty());
    }
}

fn a_waived_tan_does_not_accept_a_transfer_held_for_its_payee_check<F: Flavour>() {
    // 3076 beside 3090, neither 3945 nor 3091: the bank waives the TAN and
    // still wants the check decided. Not executed, and not sent again.
    let hktan = Target::Segment(kontofux_fints::types::SegmentId::from_static("HKTAN"));
    let edits = [Reshape::Remove(ReturnCode::APPROVAL_VOID), Reshape::add(hktan, ReturnCode::SCA_EXEMPT)];
    let scenario = keeping()
        .payee_check(PayeeOutcome::NoMatch)
        .internal_payee_check(true)
        .sca(TRANSFER, Sca::Required)
        .reshape(At::Transaction(TRANSFER), edits);
    let (bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), transfer()).unwrap_err();

    assert!(matches!(&error, Error::InDoubt(_)), "{error:?}");
    assert_eq!((bank.ledger().submissions(TRANSFER), bank.ledger().executed().len()), (1, 0));
}

fn an_answer_with_neither_accounts_nor_3010_is_no_empty_list<F: Flavour>() {
    let hicub = kontofux_fints::types::SegmentId::from_static("HICUB");
    let scenario = keeping().reshape(At::Transaction(LIST), [Reshape::Omit(hicub)]);
    let (_bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), RecipientAccounts::of(fixtures::account())).unwrap_err();

    assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if *id == hicub), "{error:?}");
}

#[test]
fn an_unreadable_recipient_leaves_the_others_and_marks_the_list_incomplete() {
    let spoiled = Reshape::Bytes {
        segment: kontofux_fints::types::SegmentId::from_static("HICUB"),
        find: fixtures::PAYEE_IBAN.as_bytes().to_vec(),
        replace: b"DE84000000009876543211".to_vec(),
    };
    let (_bank, mut access) = session::<crate::support::Blocking>(keeping().reshape(At::Transaction(LIST), [spoiled]));

    let reply = done(access.execute(&fixtures::credentials(), RecipientAccounts::of(fixtures::account())));

    assert_eq!(ibans(reply.value()), [fixtures::SECOND_IBAN]);
    let incomplete = |note: &kontofux_fints::feedback::Diagnostic| {
        matches!(note, kontofux_fints::feedback::Diagnostic::Incomplete(_))
    };
    assert!(reply.diagnostics().iter().any(incomplete), "{:?}", reply.diagnostics());
}
