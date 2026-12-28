//! The lists of held orders and the status of an instant payment without
//! the user (`standing_orders_without_tan`,
//! `scheduled_transfers_without_tan`, `instant_status_without_tan`), as an application reads them with a
//! synchronisation in the background: no TAN and no approval is ever asked
//! for, and the result says whether the bank wants one, does not offer the
//! list, failed, or gave a part of it.

use kontofux_fints::error::DialogFate;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::SegmentId;
use kontofux_fints_banking::ops::{InstantPaymentStatus, PendingTransfer, StandingOrder, StandingOrderSchedule};
use kontofux_fints_banking::{Account, Error, Gap, Listed, NotOffered, OrderId, Reply, Speed, Step, Transfer};
use kontofux_fints_testkit::bank::{
    At, Fault, InstantOutcome, MockAccount, MockBank, MockStandingOrder, MockTanMethod, Reshape, Sca, Scenario, Target,
    Transaction,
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
    orders_in_an_unknown_version_are_a_gap_and_never_none,
    a_success_code_alone_is_an_empty_list,
    a_warning_alone_is_no_empty_list,
    orders_the_bank_says_are_not_all_are_incomplete,
    after_a_tan_the_codes_for_it_say_that_the_orders_are_not_all,
    harmless_warnings_and_a_continuation_leave_the_list_complete,
    the_status_of_an_instant_payment_comes_without_the_user,
    a_status_the_bank_guards_is_not_asked_for_with_a_tan,
    a_refusal_of_the_status_that_ends_the_dialog_says_so,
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
        assert!(said(ReturnCode::TOUCHDOWN) && said(code(20)), "of every page");
    }
}

fn an_account_without_orders_says_so<F: Flavour>() {
    let (_mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);

    for read in calls() {
        let reply = read(&mut bank, &account).unwrap();

        assert_eq!(*reply.value(), 0);
        assert!(reply.feedback().contains(ReturnCode::NO_ENTRIES), "the bank's word");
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
    let cut = |id| [Reshape::add(Target::Segment(SegmentId::from_static(id)), ReturnCode::TOUCHDOWN)];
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
    let aborted = code(9800);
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

/// The answer's segment `number` (the first order is 4) of the list that
/// `id` asks for in version 9, which the library does not know.
fn in_version_9(id: &str, number: u16) -> Reshape {
    Reshape::Bytes {
        segment: SegmentId::from_static(if id == "HKCDB" { "HICDB" } else { "HICSB" }),
        find: format!(":{number}:2:").into_bytes(),
        replace: format!(":{number}:9:").into_bytes(),
    }
}

/// The three orders of each list in one answer, changed by `edits`.
fn edited(edits: impl Fn(&'static str) -> Vec<Reshape>) -> Scenario {
    let scenario = holding().standing_orders_per_page(9).entries_per_page(SCHEDULED, 9);
    let scenario = scenario.reshape(At::Transaction(STANDING), edits("HKCDB"));
    scenario.reshape(At::Transaction(SCHEDULED), edits("HKCSB"))
}

/// Both lists as [`lists`], without and with `without_tan`: what the bank
/// sent is judged the same.
fn calls<B: Facade>() -> [Read<B>; 4] {
    let [(_, _, standing), (_, _, scheduled)] = lists();
    [
        standing,
        scheduled,
        |bank, account| {
            Ok(done(Ok(bank.standing_orders(&fixtures::credentials(), account)?)).map(|orders| orders.len()))
        },
        |bank, account| {
            Ok(done(Ok(bank.scheduled_transfers(&fixtures::credentials(), account)?)).map(|orders| orders.len()))
        },
    ]
}

/// The gap of an incomplete list and how many orders were read.
fn incomplete(error: Error) -> (Vec<Gap>, usize) {
    let Error::Incomplete(incomplete) = error else { panic!("{error:?}") };
    let standing = incomplete.partial::<Vec<Listed<StandingOrder>>>().map(|reply| reply.value().len());
    let scheduled = incomplete.partial::<Vec<Listed<PendingTransfer>>>().map(|reply| reply.value().len());
    (incomplete.gaps().to_vec(), standing.or(scheduled).expect("a partial list"))
}

fn orders_in_an_unknown_version_are_a_gap_and_never_none<F: Flavour>() {
    // All three orders, and one of them between two that are read.
    for (numbers, left_out) in [(vec![4, 5, 6], 3), (vec![5], 1)] {
        for read in calls() {
            let edits = |id| numbers.iter().map(|number| in_version_9(id, *number)).collect();
            let (_mock, mut bank, account) = session::<F>(edited(edits));

            let error = read(&mut bank, &account).unwrap_err();

            let expected = (vec![Gap::EntriesLeftOut { count: left_out }], 3 - numbers.len());
            assert_eq!(incomplete(error), expected);
            assert!(bank.is_logged_in());
        }
    }
}

fn code(code: u16) -> ReturnCode {
    ReturnCode::new(code).unwrap()
}

/// The answer to `id` with `message` for the message and `segment` for the
/// request alone.
fn coded(id: &'static str, message: &[u16], segment: &[u16]) -> Vec<Reshape> {
    let list = Target::Segment(SegmentId::from_static(id));
    let mut edits = vec![Reshape::Clear(Target::Message), Reshape::Clear(list)];
    edits.extend(message.iter().map(|said| Reshape::add(Target::Message, code(*said))));
    edits.extend(segment.iter().map(|said| Reshape::add(list, code(*said))));
    edits
}

/// Both lists without an order, answered with [`coded`].
fn answered(message: &[u16], segment: &[u16]) -> Scenario {
    edited(|id| {
        let answer = SegmentId::from_static(if id == "HKCDB" { "HICDB" } else { "HICSB" });
        [vec![Reshape::Omit(answer)], coded(id, message, segment)].concat()
    })
}

fn a_success_code_alone_is_an_empty_list<F: Flavour>() {
    // Some banks answer without an order and without 3010. The success of
    // the message counts where the bank has no code for the request.
    for (message, segment) in [(&[10][..], &[20][..]), (&[10], &[3010]), (&[10], &[]), (&[10], &[20, 3060])] {
        for read in calls() {
            let (_mock, mut bank, account) = session::<F>(answered(message, segment));

            let reply = read(&mut bank, &account).unwrap();

            assert_eq!(*reply.value(), 0, "{message:?} {segment:?}");
            assert_eq!(reply.feedback().contains(ReturnCode::NO_ENTRIES), segment.contains(&3010));
        }
    }
}

fn a_warning_alone_is_no_empty_list<F: Flavour>() {
    // An application that took it for "none" would drop what it kept.
    let answers: [(&[u16], &[u16]); 7] = [
        (&[], &[3955]),
        (&[], &[3080]),
        (&[10], &[3955]),
        (&[10], &[3000]),
        (&[10], &[20, 3080]),
        (&[10], &[900]),
        (&[10, 3080], &[]),
    ];
    for (message, segment) in answers {
        for read in calls() {
            let (_mock, mut bank, account) = session::<F>(answered(message, segment));

            let error = read(&mut bank, &account).unwrap_err();

            assert!(matches!(error, Error::Rejected(_)), "{message:?} {segment:?}: {error:?}");
            let said = error.feedback().expect("the bank's codes");
            assert!(segment.iter().chain(message).all(|code| said.contains(self::code(*code))));
            assert_eq!((error.dialog(), bank.is_logged_in()), (DialogFate::Alive, true));
            done(bank.accounts(&fixtures::credentials()));
        }
    }
}

fn orders_the_bank_says_are_not_all_are_incomplete<F: Flavour>() {
    // "Auftrag nur teilweise ausgeführt", "Es liegen weitere Informationen
    // vor", and no point to continue from.
    let answers: [(&[u16], &[u16]); 5] =
        [(&[10], &[20, 3000]), (&[10], &[20, 3080]), (&[10], &[3080]), (&[10, 3080], &[20]), (&[10, 3000], &[])];
    for (message, segment) in answers {
        for read in calls() {
            let (_mock, mut bank, account) = session::<F>(edited(|id| coded(id, message, segment)));

            let error = read(&mut bank, &account).unwrap_err();

            assert_eq!(incomplete(error), (vec![Gap::CutWithoutContinuation], 3), "{message:?} {segment:?}");
            assert!(bank.is_logged_in());
        }
    }
}

fn after_a_tan_the_codes_for_it_say_that_the_orders_are_not_all<F: Flavour>() {
    // The answer to the TAN refers to its HKTAN, not to the list.
    let scenario = || guarded(Sca::Required).standing_orders_per_page(9).entries_per_page(SCHEDULED, 9);
    let (mock, _bank, _account) = session::<F>(scenario());
    let authorisation = At::Message(u32::try_from(flow::messages(&mock)).unwrap() + 2);
    let hktan = Target::Segment(SegmentId::from_static("HKTAN"));
    for (said, complete) in [(3080, false), (3000, false), (3060, true)] {
        let edited = || scenario().reshape(authorisation, [Reshape::add(hktan, code(said))]);
        let credentials = fixtures::credentials();

        let (_mock, mut bank, account) = session::<F>(edited());
        let step = bank.standing_orders(&credentials, &account).unwrap();
        let standing = finish(&mut bank, step).map(|reply| reply.map(|orders| orders.len()));
        let (_mock, mut bank, account) = session::<F>(edited());
        let step = bank.scheduled_transfers(&credentials, &account).unwrap();
        let scheduled = finish(&mut bank, step).map(|reply| reply.map(|orders| orders.len()));

        for list in [standing, scheduled] {
            match list {
                Ok(reply) => {
                    assert_eq!((*reply.value(), complete), (3, true));
                    assert!(reply.feedback().contains(code(said)), "the edit reached the answer");
                }
                Err(error) => {
                    assert_eq!((incomplete(error), complete), ((vec![Gap::CutWithoutContinuation], 3), false));
                }
            }
        }
    }
}

fn harmless_warnings_and_a_continuation_leave_the_list_complete<F: Flavour>() {
    let harmless: [(&[u16], &[u16]); 4] =
        [(&[3060], &[20]), (&[10], &[20, 3060]), (&[10], &[20, 3076]), (&[10, 1060], &[20, 3050])];
    let whole = harmless.map(|(message, segment)| edited(|id| coded(id, message, segment)));
    // The first of two pages says 3040 and 3080: the second one has the rest.
    let more = |id| [Reshape::add(Target::Segment(SegmentId::from_static(id)), code(3080))];
    let paged = holding().reshape(At::Transaction(STANDING), more("HKCDB"));
    let paged = paged.reshape(At::Transaction(SCHEDULED), more("HKCSB"));
    for scenario in whole.into_iter().chain([paged]) {
        for read in calls() {
            let (_mock, mut bank, account) = session::<F>(scenario.clone());

            assert_eq!(*read(&mut bank, &account).unwrap().value(), 3);
        }
    }
}

const STATUS: Transaction = Transaction::InstantStatus;

/// As [`session`], with an instant payment the bank has not settled yet.
fn instant<F: Flavour>(
    scenario: Scenario,
) -> (MockBank, F::Bank<kontofux_fints::store::MemoryStore>, Account, OrderId) {
    let (mock, mut bank) = logged_in::<F>(scenario.instant_outcome(InstantOutcome::Pending { queries: 1 }));
    let account = flow::first_account(&mut bank);
    let transfer = Transfer::new("Stadtwerke", fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(6_000));
    let step = flow::transfer(&mut bank, &account, &transfer, Speed::Instant).unwrap();
    let receipt = finish(&mut bank, step).unwrap();
    let order_id = receipt.value().order_id().expect("the id of the payment").clone();
    (mock, bank, account, order_id)
}

fn the_status_of_an_instant_payment_comes_without_the_user<F: Flavour>() {
    let (mock, mut bank, account, order_id) = instant::<F>(Scenario::new());
    let credentials = fixtures::credentials();

    let first = bank.instant_status_without_tan(&credentials, &account, &order_id).unwrap();
    let second = bank.instant_status_without_tan(&credentials, &account, &order_id).unwrap();

    let is_final = |reply: &Reply<InstantPaymentStatus>| reply.value().status().map(|status| status.is_final());
    assert_eq!((is_final(&first), is_final(&second)), (Some(false), Some(true)));
    assert!(first.feedback().contains(ReturnCode::INSTANT_STATUS_OPEN), "what the bank said is kept");
    assert_eq!((second.value().order_id(), mock.ledger().submissions(STATUS)), (&order_id, 2));
}

fn a_status_the_bank_guards_is_not_asked_for_with_a_tan<F: Flavour>() {
    let needs_tan = |result: Result<Reply<InstantPaymentStatus>, Error>| {
        assert_needs_tan(result.map(|reply| reply.map(|_| 0)), "HKIPS")
    };
    let announced = || Scenario::new().sca(STATUS, Sca::Required);
    let unannounced = || announced().hipins_without_tan(STATUS);
    let app = || MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let banks = [
        (announced(), 0),
        (Scenario::new().sca(STATUS, Sca::Exempt), 0),
        (unannounced(), 1),
        (announced().tan_method(app()), 0),
        (unannounced().tan_method(app()), 1),
    ];
    for (scenario, asked) in banks {
        let (mock, mut bank, account, order_id) = instant::<F>(scenario);
        let credentials = fixtures::credentials();
        let authorised = mock.ledger().sent("HKTAN").len();

        // The second time the bank's 9075 is known.
        needs_tan(bank.instant_status_without_tan(&credentials, &account, &order_id));
        needs_tan(bank.instant_status_without_tan(&credentials, &account, &order_id));

        assert_eq!(mock.ledger().submissions(STATUS), asked);
        assert_eq!(mock.ledger().sent("HKTAN").len(), authorised, "nothing the bank could ask the user with");
        assert!(bank.is_logged_in());
        // The same dialog, with the user there.
        let step = bank.instant_status(&credentials, &account, &order_id);
        let (reply, _) = finish_counting(&mut bank, step);
        assert_eq!(reply.value().order_id(), &order_id);
    }
}

fn a_refusal_of_the_status_that_ends_the_dialog_says_so<F: Flavour>() {
    let banks = [
        Scenario::new().fault(At::Transaction(STATUS), Fault::Refused(ReturnCode::SCA_MISSING)),
        Scenario::new()
            .sca(STATUS, Sca::Required)
            .hipins_without_tan(STATUS)
            .reshape(At::Transaction(STATUS), [Reshape::add(Target::Message, code(9800))]),
    ];
    for scenario in banks {
        let (_mock, mut bank, account, order_id) = instant::<F>(scenario);

        let error = bank.instant_status_without_tan(&fixtures::credentials(), &account, &order_id).unwrap_err();

        assert!(!matches!(error, Error::NotOffered(_)), "{error:?}");
        assert!(error.feedback().is_some_and(|said| said.contains(ReturnCode::SCA_MISSING)), "{error:?}");
        assert_eq!((error.dialog(), bank.is_logged_in()), (DialogFate::Closed, false));
    }
}
