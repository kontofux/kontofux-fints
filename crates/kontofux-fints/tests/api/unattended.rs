//! Lists of held orders for an application that reads them on its own:
//! `without_tan` never lets the standing orders (`HKCDB`) or the scheduled
//! transfers (`HKCSB`) reach the user's phone, on no page, whether the bank
//! announces that it wants a TAN or not.

use kontofux_fints::Error;
use kontofux_fints::blocking::DialogState;
use kontofux_fints::error::NotOffered;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{Operation, PageCursor, Paged, ScheduledTransfer, ScheduledTransfers, StandingOrders};
use kontofux_fints::sca::Challenge;
use kontofux_fints::store::MemoryStore;
use kontofux_fints_testkit::bank::{MockBank, MockStandingOrder, MockTanMethod, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, run, session};
use crate::support::{Driver, Flavour};

const STANDING: Transaction = Transaction::StandingOrders;
const SCHEDULED: Transaction = Transaction::ScheduledTransfers;

both_drivers!(
    without_a_need_for_a_tan_every_page_comes,
    nothing_is_sent_where_hipins_demands_a_tan,
    a_9075_against_hipins_is_not_sent_again,
    no_approval_is_started_and_the_dialog_goes_on,
);

fn standing() -> StandingOrders {
    StandingOrders::of(fixtures::account()).without_tan()
}

fn scheduled() -> ScheduledTransfers {
    ScheduledTransfers::of(fixtures::account()).without_tan()
}

/// A session at a bank that holds three standing orders and three scheduled
/// transfers.
fn holding<F: Flavour>(scenario: Scenario) -> (MockBank, F::Access<MemoryStore>) {
    let monthly = kontofux_fints::op::StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();
    let order = |id: &str| {
        let document = fixtures::transfer_document(5_000, id);
        MockStandingOrder::new(fixtures::iban(fixtures::IBAN), id, document, monthly.clone())
    };
    let scenario = ["SO-1", "SO-2", "SO-3"].into_iter().fold(scenario, |bank, id| bank.standing_order(order(id)));
    let (bank, mut access) = session::<F>(scenario);
    for id in ["ST-1", "ST-2", "ST-3"] {
        let on = kontofux_fints::op::RequestedExecution::On(fixtures::date(2, 1));
        let document = fixtures::transfer_document(5_000, id).with_requested_execution(on);
        run(&mut access, ScheduledTransfer::new(fixtures::account(), document)).unwrap();
    }
    (bank, access)
}

fn authentication_required(error: &Error) -> bool {
    matches!(error, Error::NotOffered(NotOffered::AuthenticationRequired { .. }))
}

fn without_a_need_for_a_tan_every_page_comes<F: Flavour>() {
    fn pages<D: Driver, T, O: Paged<Output = Vec<T>>>(access: &mut D, request: O, alone: fn(&O) -> bool) -> Vec<usize> {
        let (mut cursor, mut pages) = (PageCursor::new(request, 10), Vec::new());
        while let Some(request) = cursor.next_request() {
            let request = request.unwrap();
            assert!(alone(&request), "no page may ask the user");
            let reply = done(access.execute(&fixtures::credentials(), request));
            cursor.record_page(&reply);
            pages.push(reply.value().len());
        }
        pages
    }
    let (_bank, mut access) = holding::<F>(Scenario::new().standing_orders_per_page(2).entries_per_page(SCHEDULED, 2));

    assert_eq!(pages(&mut access, standing(), StandingOrders::is_without_tan), [2, 1]);
    assert_eq!(pages(&mut access, scheduled(), ScheduledTransfers::is_without_tan), [2, 1]);
    assert!(!StandingOrders::of(fixtures::account()).is_without_tan(), "only where the application says so");
    assert!(!ScheduledTransfers::of(fixtures::account()).is_without_tan());
}

fn nothing_is_sent_where_hipins_demands_a_tan<F: Flavour>() {
    fn refused<D: Driver, O: Operation>(bank: &MockBank, access: &mut D, request: O) {
        let sent = flow::messages(bank);
        let error = access.execute(&fixtures::credentials(), request).unwrap_err();
        assert!(authentication_required(&error), "{error:?}");
        assert_eq!(flow::messages(bank), sent, "nothing was sent");
        assert!(access.dialog_state() == DialogState::Open, "the dialog is as before");
    }
    // Also where the bank would exempt the request (3076): only the bank
    // knows that before it is sent.
    for sca in [Sca::Required, Sca::Exempt] {
        let (bank, mut access) = holding::<F>(Scenario::new().sca(STANDING, sca).sca(SCHEDULED, sca));

        refused(&bank, &mut access, standing());
        refused(&bank, &mut access, scheduled());
    }
}

/// A bank that wants a TAN for both lists and does not say so in `HIPINS`.
fn unannounced() -> Scenario {
    let scenario = Scenario::new().sca(STANDING, Sca::Required).sca(SCHEDULED, Sca::Required);
    scenario.hipins_without_tan(STANDING).hipins_without_tan(SCHEDULED)
}

fn a_9075_against_hipins_is_not_sent_again<F: Flavour>() {
    fn refused<D: Driver, O: Operation + Clone>(bank: &MockBank, access: &mut D, request: O, list: Transaction) {
        let credentials = fixtures::credentials();

        let error = access.execute(&credentials, request.clone()).unwrap_err();

        let demanded = error.feedback().is_some_and(|codes| codes.contains(ReturnCode::SCA_MISSING));
        assert!(matches!(&error, Error::Rejected(_)) && demanded, "{error:?}");
        assert_eq!(bank.ledger().submissions(list), 1);
        assert!(access.dialog_state() == DialogState::Open);
        let learned = access.execute(&credentials, request).unwrap_err();
        assert!(authentication_required(&learned), "{learned:?}");
        assert_eq!(bank.ledger().submissions(list), 1, "not asked again without a TAN");
    }
    let (bank, mut access) = holding::<F>(unannounced());

    refused(&bank, &mut access, standing(), STANDING);
    refused(&bank, &mut access, scheduled(), SCHEDULED);
}

fn no_approval_is_started_and_the_dialog_goes_on<F: Flavour>() {
    let method = || MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let (bank, mut access) = holding::<F>(unannounced().tan_method(method()));
    let credentials = fixtures::credentials();
    let authorised = bank.ledger().sent("HKTAN").len();

    for _ in 0..2 {
        access.execute(&credentials, standing()).unwrap_err();
        access.execute(&credentials, scheduled()).unwrap_err();
    }

    assert_eq!(bank.ledger().sent("HKTAN").len(), authorised, "nothing the bank could ask the user with");
    // The same dialog, and with the user there the list comes.
    let step = access.execute(&credentials, StandingOrders::of(fixtures::account()));
    let approval = Challenge::Decoupled(flow::decoupled(step));
    assert_eq!(flow::finish(&mut access, approval).unwrap().value().len(), 3);
}
