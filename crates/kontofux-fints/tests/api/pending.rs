//! The bank's own list of transactions not booked yet, `HKVMK` [Messages
//! C.2.1.1.5]: whether it is offered, its pages, its TAN, and the request
//! that must not need the user.

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::{NotOffered, ProtocolError};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{Collector, PayloadFormat, PendingTransactions};
use kontofux_fints::sca::Step;
use kontofux_fints::state::{Availability, Service, TanNeed};
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{At, MockAccount, MockPendingItems, Reshape, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, answer, done, session};
use crate::support::{Driver, Flavour};

const VMK: Transaction = Transaction::PendingTransactions;

/// The document of the fixtures, cut into `pages` pages anywhere.
fn items(pages: usize) -> MockPendingItems {
    let document = fixtures::pending_items_document();
    let len = document.len().div_ceil(pages);
    MockPendingItems::new(fixtures::iban(fixtures::IBAN), document.chunks(len).map(<[u8]>::to_vec).collect())
}

fn request() -> PendingTransactions {
    PendingTransactions::of(fixtures::account())
}

/// The bytes of all pages, and how many challenges they needed.
fn collect<D: Driver>(access: &mut D, op: PendingTransactions) -> Result<(Option<Vec<u8>>, usize), Error> {
    let credentials = fixtures::credentials();
    let (mut document, mut challenges) = (Collector::new(1 << 16), 0);
    let mut pages = access.pages(&credentials, op);
    let mut next = D::next_page(&mut pages);
    while let Some(page) = next {
        next = match page? {
            Step::Done(reply) => {
                if let Some(fragment) = reply.into_value().pending {
                    document.push(fragment).unwrap();
                }
                D::next_page(&mut pages)
            }
            Step::Challenge(challenge) => {
                challenges += 1;
                Some(D::resume_page(&mut pages, answer(challenge)))
            }
        };
    }
    let document = document.finish().inspect(|document| assert_eq!(document.format(), &PayloadFormat::Mt942));
    Ok((document.map(|document| document.into_bytes()), challenges))
}

both_drivers!(
    the_pages_join_to_the_banks_document,
    several_documents_of_one_answer_are_joined_in_order,
    the_request_names_one_account_and_never_all,
    no_items_is_an_empty_page,
    an_answer_without_items_that_does_not_say_so_is_an_error,
    a_bank_that_does_not_offer_it_is_not_asked,
    an_account_without_the_right_is_not_asked,
    a_refusal_leaves_the_dialog_open,
    a_tan_can_be_asked_for_on_any_page,
    without_tan_nothing_is_sent_where_hipins_demands_one,
    without_tan_a_9075_against_hipins_is_not_sent_again,
    with_a_tan_allowed_a_9075_against_hipins_is_sent_again,
);

fn the_pages_join_to_the_banks_document<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().pending_items(items(3)));

    let collected = collect(&mut access, request().without_tan()).unwrap();

    assert_eq!(collected, (Some(fixtures::pending_items_document()), 0));
    assert_eq!(bank.ledger().submissions(VMK), 3);
}

fn several_documents_of_one_answer_are_joined_in_order<F: Flavour>() {
    // "HIVMK … Anzahl: n": before and after a change of the account's
    // currency the bank has two documents for one account.
    let documents = vec![b"\r\n:20:A\r\n-".to_vec(), b"\r\n:20:B\r\n-".to_vec()];
    let two = MockPendingItems::segments(fixtures::iban(fixtures::IBAN), vec![documents]);
    let (_bank, mut access) = session::<F>(Scenario::new().pending_items(two));

    let (document, _) = collect(&mut access, request()).unwrap();

    assert_eq!(document.as_deref(), Some(b"\r\n:20:A\r\n-\r\n:20:B\r\n-".as_slice()));
}

fn the_request_names_one_account_and_never_all<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().pending_items(items(2)));

    collect(&mut access, request()).unwrap();

    let ledger = bank.ledger();
    let sent: Vec<_> =
        ledger.sent("HKVMK").iter().map(|segment| String::from_utf8_lossy(segment).into_owned()).collect();
    assert_eq!(sent.len(), 2);
    let elements: Vec<Vec<&str>> =
        sent.iter().map(|segment| segment.trim_end_matches('\'').split('+').collect()).collect();
    assert!(elements.iter().all(|elements| elements[2] == "N"), "\"Alle Konten\" is N: {sent:?}");
    assert!(elements.iter().all(|elements| elements[1].starts_with("0532013000")), "{sent:?}");
    assert_eq!(elements[0].len(), 3, "no number of entries, no touchdown point: {sent:?}");
    assert_eq!((elements[1][3], elements[1][4]), ("", "TESTKIT-PAGE-2"), "{sent:?}");
}

fn no_items_is_an_empty_page<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new());

    let reply = done(access.execute(&fixtures::credentials(), request()));

    assert!(reply.value().pending.is_none() && reply.touchdown().is_none());
    assert!(reply.feedback().contains(ReturnCode::NO_ENTRIES));
}

fn an_answer_without_items_that_does_not_say_so_is_an_error<F: Flavour>() {
    // 0020 without HIVMK: "no items" is a fact the bank has to state.
    let omitted = [Reshape::Omit(SegmentId::from_static("HIVMK"))];
    let scenario = Scenario::new().pending_items(items(1)).reshape(At::Transaction(VMK), omitted);
    let (_bank, mut access) = session::<F>(scenario);

    let error = access.execute(&fixtures::credentials(), request()).unwrap_err();

    let missing = |id: SegmentId| id.as_str() == "HIVMK";
    assert!(matches!(&error, Error::Protocol(ProtocolError::MissingSegment(id)) if missing(*id)), "{error:?}");
}

fn a_bank_that_does_not_offer_it_is_not_asked<F: Flavour>() {
    let (bank, mut access) = session::<F>(Scenario::new().not_offered(VMK));
    let messages = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), request()).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::Transaction { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), messages, "nothing was sent");
    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.service(Service::PendingTransactions, None), Availability::NotOffered);
}

fn an_account_without_the_right_is_not_asked<F: Flavour>() {
    let account = MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(VMK);
    let (bank, mut access) = session::<F>(Scenario::new().accounts(vec![account]));
    let messages = flow::messages(&bank);

    let error = access.execute(&fixtures::credentials(), request()).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotPermitted { .. })), "{error:?}");
    assert_eq!(flow::messages(&bank), messages, "nothing was sent");
    let (state, known) = (access.state(), access.state().user().unwrap().accounts()[0].clone());
    let service = |account| state.capabilities().service(Service::PendingTransactions, account);
    assert_eq!(service(Some(&known)), Availability::NotOffered, "not for this account");
    assert_eq!(service(None), Availability::Offered { tan: TanNeed::NotRequired }, "the bank has it");
}

fn a_refusal_leaves_the_dialog_open<F: Flavour>() {
    let refused = ReturnCode::new(9210).unwrap();
    let (_bank, mut access) = session::<F>(Scenario::new().reject(VMK, refused, "Keine gültige Kontoverbindung"));

    let error = access.execute(&fixtures::credentials(), request()).unwrap_err();

    assert!(matches!(&error, Error::Rejected(rejection) if rejection.feedback().contains(refused)), "{error:?}");
    assert!(access.dialog_state() == DialogState::Open);
}

fn a_tan_can_be_asked_for_on_any_page<F: Flavour>() {
    let (_bank, mut access) = session::<F>(Scenario::new().pending_items(items(2)).sca_on_page(VMK, 2));
    let need = access.state().capabilities().service(Service::PendingTransactions, None);
    assert_eq!(need, Availability::Offered { tan: TanNeed::Required });

    let collected = collect(&mut access, request()).unwrap();

    assert_eq!(collected, (Some(fixtures::pending_items_document()), 1), "nothing of page one was lost");
}

fn without_tan_nothing_is_sent_where_hipins_demands_one<F: Flavour>() {
    // Also where the bank would exempt the request (3076): only the bank
    // knows that before it is sent.
    for sca in [Sca::Required, Sca::Exempt] {
        let (bank, mut access) = session::<F>(Scenario::new().pending_items(items(1)).sca(VMK, sca));
        let messages = flow::messages(&bank);

        let error = access.execute(&fixtures::credentials(), request().without_tan()).unwrap_err();

        assert!(matches!(error, Error::NotOffered(NotOffered::AuthenticationRequired { .. })), "{error:?}");
        assert_eq!(flow::messages(&bank), messages, "nothing was sent");
        assert!(access.dialog_state() == DialogState::Open, "the dialog is as before");
    }
}

fn without_tan_a_9075_against_hipins_is_not_sent_again<F: Flavour>() {
    // HIPINS exempts HKVMK, the bank wants a TAN after all: sent again with
    // HKTAN it would be a challenge, a message on the user's phone.
    let scenario = Scenario::new().pending_items(items(1)).sca(VMK, Sca::Required).hipins_without_tan(VMK);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let error = access.execute(&credentials, request().without_tan()).unwrap_err();

    let demanded = |error: &Error| error.feedback().is_some_and(|codes| codes.contains(ReturnCode::SCA_MISSING));
    assert!(matches!(&error, Error::Rejected(_)) && demanded(&error), "{error:?}");
    assert_eq!(bank.ledger().submissions(VMK), 1);
    assert!(access.dialog_state() == DialogState::Open);

    let learned = access.execute(&credentials, request().without_tan()).unwrap_err();
    assert!(matches!(learned, Error::NotOffered(NotOffered::AuthenticationRequired { .. })), "{learned:?}");
    assert_eq!(bank.ledger().submissions(VMK), 1, "not asked again without a TAN");
}

fn with_a_tan_allowed_a_9075_against_hipins_is_sent_again<F: Flavour>() {
    let scenario = Scenario::new().pending_items(items(1)).sca(VMK, Sca::Required).hipins_without_tan(VMK);
    let (_bank, mut access) = session::<F>(scenario);

    let collected = collect(&mut access, request()).unwrap();

    assert_eq!(collected, (Some(fixtures::pending_items_document()), 1));
}
