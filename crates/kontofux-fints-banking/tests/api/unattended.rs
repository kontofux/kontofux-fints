//! The lists of held orders without the user (`standing_orders_without_tan`,
//! `scheduled_transfers_without_tan`), as an application reads them with a
//! synchronisation in the background: no TAN and no approval is ever asked
//! for, and the result says whether the bank wants one, does not offer the
//! list, failed, or gave a part of it.

use kontofux_fints::error::DialogFate;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints_banking::ops::StandingOrderSchedule;
use kontofux_fints_banking::{Account, Error, Gap, NotOffered, Reply, Step, Transfer};
use kontofux_fints_testkit::bank::{
    At, Fault, MockAccount, MockBank, MockStandingOrder, MockTanMethod, Reshape, Sca, Scenario, Target, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, finish, finish_counting, logged_in};
use crate::support::{Facade, Flavour};

const STANDING: Transaction = Transaction::StandingOrders;
const SCHEDULED: Transaction = Transaction::ScheduledTransfers;

both_facades!(
    a_list_that_needs_no_tan_comes_whole_with_what_the_bank_said,
    an_account_without_orders_says_so,
    a_bank_that_announces_a_tan_is_not_asked,
    a_tan_demanded_against_hipins_is_not_triggered,
    no_approval_is_started_and_the_dialog_goes_on,
    a_list_that_is_not_there_is_no_list_with_a_tan,
    a_cut_list_is_incomplete,
    a_refusal_that_ends_the_dialog_says_so,
);

/// How many orders one of the two lists has, read without the user.
type Read<B> = fn(&mut B, &Account) -> Result<Reply<usize>, Error>;

/// Both lists: the transaction, its segment, the call.
fn lists<B: Facade>() -> [(Transaction, &'static str, Read<B>); 2] {
    [
        (STANDING, "HKCDB", |bank, account| {
            Ok(bank.standing_orders_without_tan(&fixtures::credentials(), account)?.map(|orders| orders.len()))
        }),
        (SCHEDULED, "HKCSB", |bank, account| {
            Ok(bank.scheduled_transfers_without_tan(&fixtures::credentials(), account)?.map(|orders| orders.len()))
        }),
    ]
}

/// A bank with three standing orders, two entries of a list per answer.
fn holding() -> Scenario {
    let monthly = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();
    let order = |id: &str| {
        let document = fixtures::transfer_document(5_000, id);
        MockStandingOrder::new(fixtures::iban(fixtures::IBAN), id, document, monthly.clone())
    };
    ["SO-1", "SO-2", "SO-3"]
        .into_iter()
        .fold(Scenario::new(), |bank, id| bank.standing_order(order(id)))
        .standing_orders_per_page(2)
        .entries_per_page(SCHEDULED, 2)
}

/// A bank that wants a TAN for both lists.
fn guarded(sca: Sca) -> Scenario {
    holding().sca(STANDING, sca).sca(SCHEDULED, sca)
}

/// As [`guarded`], but its `HIPINS` does not say so.
fn unannounced() -> Scenario {
    guarded(Sca::Required).hipins_without_tan(STANDING).hipins_without_tan(SCHEDULED)
}

/// The user logged in at the bank of `scenario`, three scheduled transfers
/// submitted.
fn session<F: Flavour>(scenario: Scenario) -> (MockBank, F::Bank<kontofux_fints::store::MemoryStore>, Account) {
    let (mock, mut bank) = logged_in::<F>(scenario);
    let account = flow::first_account(&mut bank);
    let payee = fixtures::iban(fixtures::PAYEE_IBAN);
    for day in 1..=3 {
        let transfer = Transfer::new("Stadtwerke", payee.clone(), fixtures::euros(6_000)).purpose("Abschlag");
        let order = bank.prepare_scheduled_transfer(&account, &transfer, fixtures::date(2, day)).unwrap();
        let step = bank.submit(&fixtures::credentials(), order).unwrap();
        finish(&mut bank, step).unwrap();
    }
    (mock, bank, account)
}

/// The bank gives `segment` only with a TAN: not mistaken for anything
/// else.
fn assert_needs_tan(result: Result<Reply<usize>, Error>, segment: &str) {
    match result {
        Err(Error::NotOffered(NotOffered::AuthenticationRequired { segment: refused })) => {
            assert_eq!(refused.as_str(), segment);
        }
        other => panic!("{other:?}"),
    }
}

fn a_list_that_needs_no_tan_comes_whole_with_what_the_bank_said<F: Flavour>() {
    let (mock, mut bank, account) = session::<F>(holding());

    for (list, _, read) in lists() {
        let reply = read(&mut bank, &account).unwrap();

        assert_eq!((*reply.value(), mock.ledger().submissions(list)), (3, 2), "two pages");
        let said = |code| reply.feedback().contains(code);
        assert!(said(ReturnCode::TOUCHDOWN) && said(ReturnCode::new(20).unwrap()), "of every page");
    }
}

fn an_account_without_orders_says_so<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    for (_, _, read) in lists() {
        let reply = read(&mut bank, &account).unwrap();

        assert_eq!(*reply.value(), 0);
        assert!(reply.feedback().contains(ReturnCode::NO_ENTRIES), "the bank's word, not an answer without a list");
    }
}

fn a_bank_that_announces_a_tan_is_not_asked<F: Flavour>() {
    // Also one that would exempt the list (3076): `HIPINS` says the same.
    for sca in [Sca::Required, Sca::Exempt] {
        let (mock, mut bank, account) = session::<F>(guarded(sca));
        let sent = flow::messages(&mock);

        for (_, segment, read) in lists() {
            assert_needs_tan(read(&mut bank, &account), segment);
        }

        assert_eq!(flow::messages(&mock), sent, "nothing was sent");
        assert!(bank.is_logged_in());
    }
}

fn a_tan_demanded_against_hipins_is_not_triggered<F: Flavour>() {
    let (mock, mut bank, account) = session::<F>(unannounced());

    for (list, segment, read) in lists() {
        // The first answer (9075) and, learned, the refusal before sending
        // are the same to the application.
        assert_needs_tan(read(&mut bank, &account), segment);
        assert_needs_tan(read(&mut bank, &account), segment);
        assert_eq!(mock.ledger().submissions(list), 1);
    }

    // The call with the user there still asks and gets the list.
    let step = bank.scheduled_transfers(&fixtures::credentials(), &account);
    assert!(matches!(step, Ok(Step::Challenge(_))));
    let (reply, _) = finish_counting(&mut bank, step);
    assert_eq!(reply.value().len(), 3);
}

fn no_approval_is_started_and_the_dialog_goes_on<F: Flavour>() {
    let method = || MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    for scenario in [guarded(Sca::Required), unannounced()] {
        let (mock, mut bank, account) = session::<F>(scenario.tan_method(method()));
        let authorised = mock.ledger().sent("HKTAN").len();

        for (_, segment, read) in lists() {
            assert_needs_tan(read(&mut bank, &account), segment);
        }

        assert_eq!(mock.ledger().sent("HKTAN").len(), authorised, "nothing reaches the user's phone");
        assert!(bank.is_logged_in());
        done(bank.accounts(&fixtures::credentials()));
        drop(flow::decoupled(bank.standing_orders(&fixtures::credentials(), &account)));
    }
}

fn a_list_that_is_not_there_is_no_list_with_a_tan<F: Flavour>() {
    let forbidden =
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER).forbid(STANDING).forbid(SCHEDULED);
    let banks =
        [Scenario::new().not_offered(STANDING).not_offered(SCHEDULED), Scenario::new().accounts(vec![forbidden])];
    for (scenario, offered) in banks.into_iter().zip([false, true]) {
        let (_mock, mut bank) = logged_in::<F>(scenario);
        let account = flow::first_account(&mut bank);
        for (_, _, read) in lists() {
            let error = read(&mut bank, &account).unwrap_err();
            let expected = match &error {
                Error::NotOffered(NotOffered::Transaction { .. }) => !offered,
                Error::NotOffered(NotOffered::NotPermitted { .. }) => offered,
                _ => false,
            };
            assert!(expected, "{error:?}");
        }
    }
}

fn a_cut_list_is_incomplete<F: Flavour>() {
    // Cut (3040) without a point to continue at.
    let cut =
        |id| [Reshape::add(Target::Segment(kontofux_fints::types::SegmentId::from_static(id)), ReturnCode::TOUCHDOWN)];
    let scenario = holding().standing_orders_per_page(9).entries_per_page(SCHEDULED, 9);
    let scenario = scenario.reshape(At::Transaction(STANDING), cut("HKCDB"));
    let (_mock, mut bank, account) = session::<F>(scenario.reshape(At::Transaction(SCHEDULED), cut("HKCSB")));

    for (_, _, read) in lists() {
        let Err(Error::Incomplete(incomplete)) = read(&mut bank, &account) else { panic!("a list with a gap") };
        assert_eq!(incomplete.gaps(), [Gap::CutWithoutContinuation]);
    }
}

fn a_refusal_that_ends_the_dialog_says_so<F: Flavour>() {
    // The bank wants a TAN and closes the dialog with it: the application
    // has to log in again, which "needs a TAN" alone would hide.
    let aborted = ReturnCode::new(9800).unwrap();
    for (list, _, read) in lists() {
        let banks = [
            holding().fault(At::Transaction(list), Fault::Refused(ReturnCode::SCA_MISSING)),
            unannounced().reshape(At::Transaction(list), [Reshape::add(Target::Message, aborted)]),
        ];
        for scenario in banks {
            let (_mock, mut bank, account) = session::<F>(scenario);

            let error = read(&mut bank, &account).unwrap_err();

            assert!(!matches!(error, Error::NotOffered(_)), "{error:?}");
            assert!(error.feedback().is_some_and(|said| said.contains(ReturnCode::SCA_MISSING)), "{error:?}");
            assert_eq!((error.dialog(), bank.is_logged_in()), (DialogFate::Closed, false));
        }
    }
}
