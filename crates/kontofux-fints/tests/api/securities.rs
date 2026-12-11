//! The securities business: holdings and transactions of a depot, orders
//! and what follows them ([Messages C.4]; ARCHITECTURE §9.1), against the
//! mock bank's depots.

use kontofux_fints::Error;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::{DialogFate, NotOffered};
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{
    CancelSecuritiesOrder, ChangeSecuritiesOrder, Collector, DepotStatement, DepotTransactions, Operation,
    PayloadFormat, PriceQuality, SecuritiesOrder, SecuritiesOrderStatus, SecuritiesOrders,
};
use kontofux_fints::sca::Step;
use kontofux_fints::state::{Availability, Service, TanNeed};
use kontofux_fints::types::{AccountRef, Amount, Currency, Decimal, OrderId, OrderNumber, SegmentId};
use kontofux_fints_testkit::bank::{
    MockAccount, MockBank, MockDepot, MockImportantInformation, MockSecuritiesOrder, Sca, Scenario, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, run, session};
use crate::support::{Driver, Flavour};

/// The depot's account: national number `9900000001` at the test bank.
const DEPOT_IBAN: &str = "DE97000000009900000001";

/// An MT 535 as the bank cuts it into two pages, inside a field.
const HOLDINGS: [&[u8]; 2] = [
    b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:20C::SEME//NONREF\r\n:23G:NEWM\r\n:98A::STAT//20261203\r\n\
:22F::STTY//CUST\r\n:97A::SAFE//00000000/9900000001\r\n:17B::ACTI//Y\r\n:16S:GENL\r\n:16R:FIN\r\n:35B:ISIN DE000TEST001\r\n",
    b"Beispiel AG\r\n:93B::AGGR//UNIT/25,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/25,\r\n:16S:SUBBAL\r\n:16S:FIN\r\n-",
];

/// An MT 536 of one page.
const TRANSACTIONS: &[u8] = b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:20C::SEME//NONREF\r\n:23G:NEWM\r\n\
:69A::STAT//20261101/20261130\r\n:97A::SAFE//00000000/9900000001\r\n:17B::ACTI//N\r\n:16S:GENL\r\n-";

/// The MT 502 the application wrote.
const MT502: &[u8] = b"\r\n:16R:GENL\r\n:20C::SEME//APP-0001\r\n:23G:NEWM\r\n:16S:GENL\r\n-";

fn depot_iban() -> kontofux_fints::types::Iban {
    fixtures::iban(DEPOT_IBAN)
}

/// A bank with the depot and its holdings and transactions.
fn with_depot() -> Scenario {
    let depot = MockDepot::new(depot_iban())
        .holdings(HOLDINGS.iter().map(|page| page.to_vec()).collect())
        .transactions(vec![TRANSACTIONS.to_vec()]);
    Scenario::new().depot(depot)
}

/// The depot as the user parameter data name it: the account that permits
/// `HKWPD`, without IBAN ([Formals E.3]; [Messages C.4.3.1] "Depot" `ktv`).
fn depot<D: Driver>(access: &D) -> AccountRef {
    let user = access.state().user().expect("the UPD arrived with the login");
    let found = user.accounts().iter().find(|account| account.permits(SegmentId::from_static("HKWPD")));
    found.expect("a depot in the UPD").reference().clone()
}

/// A refusal before sending: typed, the session usable, nothing sent.
fn refused_before_sending<D: Driver, O: Operation>(bank: &MockBank, access: &mut D, op: O) -> Error {
    let sent = flow::messages(bank);
    let error = access.execute(&fixtures::credentials(), op).unwrap_err();
    assert_eq!(error.dialog(), DialogFate::Alive, "{error:?}");
    assert_eq!(flow::messages(bank), sent, "nothing may be sent");
    assert!(bank.ledger().executed().is_empty());
    error
}

fn eur(cents: i64) -> Amount {
    Amount { value: Decimal::new(cents, 2).unwrap(), currency: Currency::new("EUR").unwrap() }
}

both_drivers!(
    the_holdings_of_a_depot_are_read_through_pages,
    a_depot_without_holdings_is_an_empty_page,
    the_transactions_of_a_period_are_read,
    the_bank_says_whether_holdings_and_transactions_need_a_tan,
    a_currency_the_bank_does_not_offer_is_refused_before_sending,
    a_currency_and_price_quality_the_bank_offers_are_asked_for,
    a_depot_the_user_parameters_do_not_permit_is_refused_before_sending,
    an_order_is_authorised_with_a_tan_and_executed_once,
    an_order_carries_the_applications_reference_in_its_challenge,
    an_order_held_back_for_important_information_is_confirmed_by_the_user,
    a_missing_clearing_account_the_bank_requires_is_refused_before_sending,
    the_orders_of_a_depot_are_listed,
    a_listed_order_is_cancelled,
    a_listed_order_is_changed_within_what_the_bank_allows,
    a_change_the_bank_does_not_allow_is_refused_before_sending,
    order_copies_the_bank_does_not_allow_are_refused_before_sending,
);

fn the_holdings_of_a_depot_are_read_through_pages<F: Flavour>() {
    // [Messages C.4.3.1] HKWPD with touchdown points [Formals B.6.3]; the
    // fragments are joined before reading (`Collector`).
    let (_bank, mut access) = session::<F>(with_depot());
    let credentials = fixtures::credentials();
    let request = DepotStatement::of(depot(&access));
    let mut collector = Collector::new(1 << 20);
    let mut touchdowns = Vec::new();
    let mut pages = access.pages(&credentials, request);
    while let Some(page) = <F::Access<kontofux_fints::store::MemoryStore> as Driver>::next_page(&mut pages) {
        match page.unwrap() {
            Step::Done(reply) => {
                touchdowns.push(reply.touchdown().is_some());
                collector.push(reply.into_value().holdings.expect("a fragment")).unwrap();
            }
            Step::Challenge(challenge) => panic!("reading needs no authorisation here: {challenge:?}"),
        }
    }
    assert_eq!(touchdowns, [true, false]);
    let document = collector.finish().expect("a document");
    assert_eq!(document.format(), &PayloadFormat::Mt535);
    assert_eq!(document.bytes(), HOLDINGS.concat());
}

fn a_depot_without_holdings_is_an_empty_page<F: Flavour>() {
    // [Messages C.4.3.1] 3010 "Es liegen keine Einträge vor".
    let (_bank, mut access) = session::<F>(Scenario::new().depot(MockDepot::new(depot_iban())));
    let reply = done(access.execute(&fixtures::credentials(), DepotStatement::of(depot(&access))));
    assert_eq!(reply.value().holdings, None);
    assert!(reply.feedback().find(ReturnCode::new(3010).unwrap()).is_some());
}

fn the_transactions_of_a_period_are_read<F: Flavour>() {
    // [Messages C.4.3.2] HKWDU with a period; HIWDU with the MT 536.
    let (_bank, mut access) = session::<F>(with_depot());
    let request = DepotTransactions::of(depot(&access)).since(fixtures::date(11, 1)).until(fixtures::date(11, 30));
    let reply = done(access.execute(&fixtures::credentials(), request));
    assert_eq!(reply.touchdown(), None);
    let document = reply.into_value().transactions.expect("an MT 536");
    assert_eq!((document.format(), document.bytes()), (&PayloadFormat::Mt536, TRANSACTIONS));
}

fn the_bank_says_whether_holdings_and_transactions_need_a_tan<F: Flavour>() {
    // [PINTAN B.8.1] HIPINS "TAN erforderlich", per request segment.
    let scenario = with_depot().sca(Transaction::DepotTransactions, Sca::Required);
    let (_bank, access) = session::<F>(scenario);
    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.service(Service::Securities, None), Availability::Offered { tan: TanNeed::NotRequired });
    let transactions = capabilities.service(Service::SecuritiesTransactions, None);
    assert_eq!(transactions, Availability::Offered { tan: TanNeed::Required });
    let need = |segment| capabilities.segment_tan_need(SegmentId::from_static(segment));
    assert_eq!((need("HKWPD"), need("HKWDU")), (TanNeed::NotRequired, TanNeed::Required));
    // Not in the bank's list.
    assert_eq!(need("HKXXX"), TanNeed::Unknown);
}

fn a_currency_the_bank_does_not_offer_is_refused_before_sending<F: Flavour>() {
    // [Messages C.4.3.1] Währung der Depotaufstellung "O: „Währung der
    // Depotaufstellung wählbar“ (BPD) = „J“, N: sonst".
    let (bank, mut access) = session::<F>(with_depot());
    let request = DepotStatement::of(depot(&access)).in_currency(Currency::new("USD").unwrap());
    let error = refused_before_sending(&bank, &mut access, request);
    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
}

fn a_currency_and_price_quality_the_bank_offers_are_asked_for<F: Flavour>() {
    let (_bank, mut access) = session::<F>(with_depot().depot_currency_selectable(true));
    let request = DepotStatement::of(depot(&access))
        .in_currency(Currency::new("USD").unwrap())
        .price_quality(PriceQuality::Realtime);
    let reply = done(access.execute(&fixtures::credentials(), request));
    assert!(reply.value().holdings.is_some());
}

fn a_depot_the_user_parameters_do_not_permit_is_refused_before_sending<F: Flavour>() {
    // [Formals E.3] "Erlaubte Geschäftsvorfälle" per account.
    let accounts = vec![
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER),
        MockAccount::new(depot_iban(), fixtures::HOLDER).not_sepa().forbid(Transaction::DepotStatement),
    ];
    let scenario = Scenario::new().accounts(accounts).depot(MockDepot::new(depot_iban()));
    let (bank, mut access) = session::<F>(scenario);
    let depot = AccountRef::sepa(depot_iban(), None).with_national("9900000001", None, fixtures::bank_code()).unwrap();
    let error = refused_before_sending(&bank, &mut access, DepotStatement::of(depot));
    assert!(matches!(error, Error::NotOffered(NotOffered::NotPermitted { .. })), "{error:?}");
}

fn an_order_is_authorised_with_a_tan_and_executed_once<F: Flavour>() {
    // [Messages C.4.1.2.3] HKWPO with the application's MT 502, an order
    // with strong customer authentication; HIWPO names it.
    let (bank, mut access) = session::<F>(with_depot());
    let order = SecuritiesOrder::new(depot(&access), MT502.to_vec()).with_reference(fixtures::order_ref(1));

    let receipt = run(&mut access, order).unwrap().into_value();

    let ledger = bank.ledger();
    let [executed] = ledger.executed() else { panic!("one order executed, got {}", ledger.executed().len()) };
    assert_eq!(executed.transaction(), Transaction::SecuritiesOrder);
    assert_eq!((executed.account(), executed.document()), (&depot_iban(), MT502));
    assert_eq!(receipt.order_id().map(OrderId::as_str), Some(executed.order_id()));
    assert!(!receipt.resend_required());
    assert_eq!(receipt.status(), Some(SecuritiesOrderStatus::Recorded));
}

fn an_order_carries_the_applications_reference_in_its_challenge<F: Flavour>() {
    // ARCHITECTURE §11.1: an order's reference is on every challenge that
    // suspends it.
    let (_bank, mut access) = session::<F>(with_depot());
    let order = SecuritiesOrder::new(depot(&access), MT502.to_vec()).with_reference(fixtures::order_ref(7));
    let challenge = flow::challenge(access.execute(&fixtures::credentials(), order));
    assert_eq!(challenge.reference(), Some(&fixtures::order_ref(7)));
}

fn an_order_held_back_for_important_information_is_confirmed_by_the_user<F: Flavour>() {
    // [Messages C.4 "Angemessenheit"]: 3060, "Erneutes Senden erforderlich"
    // J and the information; "Das Kundenprodukt hat den Auftrag nach
    // Bestätigung des Kunden unverändert erneut einzureichen" with the
    // Auftragsidentifikation; only then is it executed.
    let information = MockImportantInformation::new(fixtures::date(12, 1), 4, "Bitte beachten Sie die Risikohinweise.");
    let (bank, mut access) = session::<F>(with_depot().important_information(information));
    let depot = depot(&access);

    let held = run(&mut access, SecuritiesOrder::new(depot.clone(), MT502.to_vec())).unwrap();
    assert!(held.feedback().find(ReturnCode::new(3060).unwrap()).is_some());
    assert!(held.value().resend_required());
    let [notice] = held.value().important_information() else { panic!("one notice expected") };
    assert_eq!(notice.notice(), "Bitte beachten Sie die Risikohinweise.");
    assert_eq!(notice.reference().version(), 4);
    assert!(bank.ledger().executed().is_empty(), "nothing is executed before the confirmation");

    let confirmation = SecuritiesOrder::new(depot, MT502.to_vec())
        .confirming(held.value())
        .acknowledging([notice.reference().clone()]);
    assert_eq!(confirmation.confirms(), held.value().reference().as_ref());
    let confirmed = run(&mut access, confirmation).unwrap().into_value();

    assert!(!confirmed.resend_required());
    assert_eq!(bank.ledger().executed().len(), 1);
    assert_eq!(confirmed.order_id().map(OrderId::as_str), held.value().order_id().map(OrderId::as_str));
}

fn a_missing_clearing_account_the_bank_requires_is_refused_before_sending<F: Flavour>() {
    // [Messages C.4.1.2.3] Verrechnungskonto "M: „Verrechnungskonto
    // verpflichtend“ (BPD) = „J“".
    let (bank, mut access) = session::<F>(with_depot().clearing_account_required(true));
    let depot = depot(&access);
    let error = refused_before_sending(&bank, &mut access, SecuritiesOrder::new(depot.clone(), MT502.to_vec()));
    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "clearing_account" })), "{error:?}");
    let with_account = SecuritiesOrder::new(depot, MT502.to_vec()).clearing_account(fixtures::account());
    run(&mut access, with_account).unwrap();
    assert_eq!(bank.ledger().executed().len(), 1);
}

/// A bank that holds order `WPO-1` (number 4711) of the depot, accepted.
fn with_order() -> Scenario {
    let order = MockSecuritiesOrder::new(depot_iban(), "WPO-1", SecuritiesOrderStatus::Accepted).number("4711");
    with_depot().securities_order(order)
}

fn the_orders_of_a_depot_are_listed<F: Flavour>() {
    // [Messages C.4.2.2.3] one HIWSO per order, with what a change or a
    // cancellation needs.
    let (_bank, mut access) = session::<F>(with_order());
    let orders = done(access.execute(&fixtures::credentials(), SecuritiesOrders::of(depot(&access)))).into_value();
    let [order] = orders.as_slice() else { panic!("one order expected, got {}", orders.len()) };
    assert_eq!((order.status(), order.is_changeable()), (SecuritiesOrderStatus::Accepted, true));
    assert_eq!(
        (order.order().order_id().map(OrderId::as_str), order.order().order_number().map(OrderNumber::as_str)),
        (Some("WPO-1"), Some("4711"))
    );
}

fn a_listed_order_is_cancelled<F: Flavour>() {
    // [Messages C.4.1.4] HKWPS with the listed order; status 5
    // "Orderstreichung vorgemerkt", which the next listing shows.
    let (bank, mut access) = session::<F>(with_order());
    let depot = depot(&access);
    let listed = done(access.execute(&fixtures::credentials(), SecuritiesOrders::of(depot.clone()))).into_value();

    let receipt =
        run(&mut access, CancelSecuritiesOrder::new(depot.clone(), listed[0].order().clone())).unwrap().into_value();

    assert_eq!(receipt.status(), Some(SecuritiesOrderStatus::CancellationRecorded));
    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::CancelSecuritiesOrder);
    let again = done(access.execute(&fixtures::credentials(), SecuritiesOrders::of(depot))).into_value();
    assert_eq!(again[0].status(), SecuritiesOrderStatus::CancellationRecorded);
}

fn a_listed_order_is_changed_within_what_the_bank_allows<F: Flavour>() {
    // [Messages C.4.1.3.2] only the fields to change; HIWOAS lists the
    // price limit as changeable.
    let (bank, mut access) = session::<F>(with_order());
    let depot = depot(&access);
    let listed = done(access.execute(&fixtures::credentials(), SecuritiesOrders::of(depot.clone()))).into_value();
    let change =
        ChangeSecuritiesOrder::new(depot, listed[0].order().clone()).limit_kind("LMTO").price_limit(eur(12_550));

    let receipt = run(&mut access, change).unwrap().into_value();

    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::ChangeSecuritiesOrder);
    assert_eq!(receipt.status(), Some(SecuritiesOrderStatus::ChangeRecorded));
}

fn a_change_the_bank_does_not_allow_is_refused_before_sending<F: Flavour>() {
    // [Messages D "Parameter Wertpapierorderänderung"] "Zweites Preislimit
    // änderbar" N in the mock bank's HIWOAS.
    let (bank, mut access) = session::<F>(with_order());
    let depot = depot(&access);
    let order = kontofux_fints::op::SecuritiesOrderRef::by_id(OrderId::new("WPO-1").unwrap());
    let change = ChangeSecuritiesOrder::new(depot, order).second_price_limit(eur(13_000));
    let error = refused_before_sending(&bank, &mut access, change);
    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
}

fn order_copies_the_bank_does_not_allow_are_refused_before_sending<F: Flavour>() {
    // [Messages C.4.2.2.3] Orderauskunft gewünscht "M: „Orderauskunft
    // gewünscht erlaubt“ BPD = J, N: sonst".
    let (bank, mut access) = session::<F>(with_order());
    let request = SecuritiesOrders::of(depot(&access)).with_order_copies();
    let error = refused_before_sending(&bank, &mut access, request);
    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
}
