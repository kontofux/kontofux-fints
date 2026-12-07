//! Depots in banking terms: the user's depots, their holdings and
//! transactions read into typed values across pages and challenges, and
//! the states of their orders (crate documentation, module `securities`;
//! [Messages C.4.3.1, C.4.3.2, C.4.2.2.3]; [Formals B.6.3]).
//!
//! Securities orders are deliberately not part of the facade (module
//! `securities`, "Why no orders from plain fields"): they are tested with
//! the protocol library's operations.

use kontofux_fints::op::SecuritiesOrderStatus;
use kontofux_fints_banking::securities::{PriceValue, SettlementDirection};
use kontofux_fints_banking::statement::ReadError;
use kontofux_fints_banking::{Account, Error, Period};
use kontofux_fints_banking::{Amount, Currency, Decimal, OrderId};
use kontofux_fints_testkit::bank::{MockDepot, MockSecuritiesOrder, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, finish_counting, logged_in};
use crate::support::{Facade, Flavour};

/// The depot's account: national number `9900000001` at the test bank.
const DEPOT_IBAN: &str = "DE97000000009900000001";

/// One message of an MT 535 with one position of `units` pieces worth
/// `value` euro, page `page` ("1/MORE", "2/LAST", "1/ONLY")
/// [Datenformate C.4].
fn holdings_message(page: &str, isin: &str, units: &str, value: &str) -> String {
    format!(
        "\r\n:16R:GENL\r\n:28E:{page}\r\n:20C::SEME//NONREF\r\n:23G:NEWM\r\n:98A::STAT//20261203\r\n\
:22F::STTY//CUST\r\n:97A::SAFE//00000000/9900000001\r\n:17B::ACTI//Y\r\n:16S:GENL\r\n:16R:FIN\r\n\
:35B:ISIN {isin}\r\nBeispiel AG\r\n:90B::MRKT//ACTU/EUR10,\r\n:93B::AGGR//UNIT/{units}\r\n:16R:SUBBAL\r\n\
:93C::TAVI//UNIT/AVAI/{units}\r\n:16S:SUBBAL\r\n:19A::HOLD//EUR{value}\r\n:16S:FIN\r\n:16R:ADDINFO\r\n\
:19A::HOLP//EUR{value}\r\n:16S:ADDINFO\r\n-"
    )
}

/// A statement of holdings over two messages, cut by the bank into three
/// pages, the first cut inside a field [Formals B.6.3].
fn holdings_pages() -> Vec<Vec<u8>> {
    let document = holdings_message("1/MORE", "DE000TEST001", "10,", "100,")
        + &holdings_message("2/LAST", "DE000TEST002", "5,", "50,5");
    let bytes = document.into_bytes();
    let (first, rest) = bytes.split_at(100);
    let (second, third) = rest.split_at(300);
    vec![first.to_vec(), second.to_vec(), third.to_vec()]
}

/// An MT 536 with one purchase [Datenformate C.5].
const TRANSACTIONS: &[u8] = b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:20C::SEME//NONREF\r\n:23G:NEWM\r\n\
:69A::STAT//20261101/20261130\r\n:97A::SAFE//00000000/9900000001\r\n:17B::ACTI//Y\r\n:16S:GENL\r\n:16R:FIN\r\n\
:35B:ISIN DE000TEST001\r\nBeispiel AG\r\n:16R:TRAN\r\n:16R:LINK\r\n:20C::RELA//NONREF\r\n:16S:LINK\r\n\
:16R:TRANSDET\r\n:36B::PSTA//UNIT/10,\r\n:19A::PSTA//NEUR1000,\r\n:22F::TRAN//SETT\r\n:22H::REDE//RECE\r\n\
:22H::PAYM//FREE\r\n:98A::ESET//20261110\r\n:16S:TRANSDET\r\n:16S:TRAN\r\n:16S:FIN\r\n-";

fn eur(text: &str) -> Amount {
    Amount { value: Decimal::parse(text).unwrap(), currency: Currency::EUR }
}

/// A bank with the depot, its holdings and transactions.
fn with_depot() -> Scenario {
    let depot =
        MockDepot::new(fixtures::iban(DEPOT_IBAN)).holdings(holdings_pages()).transactions(vec![TRANSACTIONS.to_vec()]);
    Scenario::new().depot(depot)
}

/// The user's depot, as the facade lists it.
fn depot<B: Facade>(bank: &B) -> Account {
    let mut depots = bank.depots();
    assert_eq!(depots.len(), 1, "one depot expected");
    depots.remove(0)
}

both_facades!(
    the_depots_are_the_accounts_that_permit_the_depot_statement,
    holdings_over_pages_are_joined_and_read,
    a_challenge_on_a_later_page_keeps_the_pages_before_it,
    the_total_value_adds_the_totals_of_the_messages,
    no_holdings_are_empty_holdings_not_an_error,
    holdings_that_cannot_be_read_are_a_read_error_and_the_dialog_stays,
    the_transactions_of_a_period_are_read,
    the_states_of_the_orders_are_listed,
    the_order_copies_of_the_states_are_read_with_the_formats_copy_reader,
    nothing_is_sent_without_a_login,
);

fn the_depots_are_the_accounts_that_permit_the_depot_statement<F: Flavour>() {
    // [Formals E.3] the depot is in the UPD only; [Messages C.10.1.3] not in
    // the SEPA account list.
    let (_mock, mut bank) = logged_in::<F>(with_depot());
    let depot = depot(&bank);
    assert_eq!((depot.reference().number(), depot.reference().iban()), (Some("9900000001"), None));
    let step = bank_accounts(&mut bank);
    let accounts = flow::finish(&mut bank, step).unwrap().into_value();
    assert!(accounts.iter().all(|account| account.reference().number() != Some("9900000001")));
}

fn bank_accounts<B: Facade>(
    bank: &mut B,
) -> kontofux_fints_banking::Step<kontofux_fints_banking::Reply<Vec<Account>>, kontofux_fints::op::Accounts> {
    bank.accounts(&fixtures::credentials()).unwrap()
}

fn holdings_over_pages_are_joined_and_read<F: Flavour>() {
    // [Messages C.4.3.1] HKWPD with touchdown points; the fragments of all
    // pages joined are one MT 535 document of two messages.
    let (_mock, mut bank) = logged_in::<F>(with_depot());
    let depot = depot(&bank);
    let step = bank.holdings(&fixtures::credentials(), &depot);
    let (reply, challenges) = finish_counting(&mut bank, step);
    let holdings = reply.into_value();
    assert_eq!(challenges, 0);
    assert!(holdings.diagnostics().is_empty(), "{:?}", holdings.diagnostics());
    assert_eq!(holdings.statements().len(), 2);
    let isins: Vec<_> = holdings.positions().map(|position| position.security().isin()).collect();
    assert_eq!(isins, [Some("DE000TEST001"), Some("DE000TEST002")]);
    let first = holdings.positions().next().unwrap();
    assert_eq!(first.price().unwrap().value(), PriceValue::Amount(eur("10")));
    let as_of = holdings.as_of().unwrap().date();
    assert_eq!((as_of.year(), as_of.month(), as_of.day()), (2026, 12, 3));
}

fn a_challenge_on_a_later_page_keeps_the_pages_before_it<F: Flavour>() {
    // Banks may ask for a TAN on any page: `resume` continues the same
    // collection.
    let scenario = with_depot().sca_on_page(Transaction::DepotStatement, 2);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let depot = depot(&bank);
    let step = bank.holdings(&fixtures::credentials(), &depot);
    let (reply, challenges) = finish_counting(&mut bank, step);
    assert_eq!(challenges, 1);
    assert_eq!(reply.value().positions().count(), 2);
}

fn the_total_value_adds_the_totals_of_the_messages<F: Flavour>() {
    // [Datenformate C.4] C:19A::HOLP// per message: 100 + 50.50 EUR.
    let (_mock, mut bank) = logged_in::<F>(with_depot());
    let depot = depot(&bank);
    let step = bank.holdings(&fixtures::credentials(), &depot);
    let (reply, _) = finish_counting(&mut bank, step);
    assert_eq!(reply.value().total_value(), Some(eur("150.5")));
}

fn no_holdings_are_empty_holdings_not_an_error<F: Flavour>() {
    // [Messages C.4.3.1] 3010 "Es liegen keine Einträge vor".
    let scenario = Scenario::new().depot(MockDepot::new(fixtures::iban(DEPOT_IBAN)));
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let depot = depot(&bank);
    let step = bank.holdings(&fixtures::credentials(), &depot);
    let (reply, _) = finish_counting(&mut bank, step);
    assert_eq!(reply.value().positions().count(), 0);
    assert_eq!(reply.value().total_value(), None);
}

fn holdings_that_cannot_be_read_are_a_read_error_and_the_dialog_stays<F: Flavour>() {
    let unreadable = MockDepot::new(fixtures::iban(DEPOT_IBAN)).holdings(vec![b"%PDF-1.7 not a statement".to_vec()]);
    let (_mock, mut bank) = logged_in::<F>(Scenario::new().depot(unreadable));
    let depot = depot(&bank);
    let error = bank.holdings(&fixtures::credentials(), &depot).unwrap_err();
    assert!(matches!(error, Error::Statement(ReadError::NotRecognised)), "{error:?}");
    assert!(bank.is_logged_in());
}

fn the_transactions_of_a_period_are_read<F: Flavour>() {
    // [Messages C.4.3.2] HKWDU for the period; the MT 536 read.
    let (_mock, mut bank) = logged_in::<F>(with_depot());
    let depot = depot(&bank);
    let period = Period::between(fixtures::date(11, 1), fixtures::date(11, 30));
    let step = bank.depot_transactions(&fixtures::credentials(), &depot, period);
    let (reply, _) = finish_counting(&mut bank, step);
    let activity = reply.into_value();
    let [(security, purchase)] = activity.transactions().collect::<Vec<_>>()[..] else { panic!("one transaction") };
    assert_eq!(security.isin(), Some("DE000TEST001"));
    assert_eq!(purchase.direction(), SettlementDirection::Receipt);
    assert_eq!(purchase.amount(), Some(eur("-1000")));
}

fn the_states_of_the_orders_are_listed<F: Flavour>() {
    // [Messages C.4.2.2.3] one state per order.
    let order = MockSecuritiesOrder::new(fixtures::iban(DEPOT_IBAN), "WPO-1", SecuritiesOrderStatus::Accepted);
    let (_mock, mut bank) = logged_in::<F>(with_depot().securities_order(order));
    let depot = depot(&bank);
    let step = bank.securities_orders(&fixtures::credentials(), &depot);
    let (reply, _) = finish_counting(&mut bank, step);
    let [state] = reply.value().as_slice() else { panic!("one order") };
    assert_eq!(
        (state.status(), state.order().order_id()),
        (SecuritiesOrderStatus::Accepted, Some(&OrderId::new("WPO-1").unwrap()))
    );
}

fn the_order_copies_of_the_states_are_read_with_the_formats_copy_reader<F: Flavour>() {
    // [Messages C.4.2.2.3] "Orderauskunft gewünscht" where HIWSOS allows it:
    // the copy is the MT 502 with `:23G:NEWM/COPY`, read by the formats
    // crate's copy reader (crate documentation, module `securities`).
    use kontofux_fints_formats::securities::{
        Instrument, Order, OrderType, Quantity, QuantityKind, Side, TradingSession, Venue,
    };
    use kontofux_fints_formats::{Limits, bridge, mt502};

    let order = Order::new(
        Side::Buy,
        kontofux_fints_formats::securities::DepotAccount::new("00000000", "9900000001"),
        Instrument::isin("DE0005140008").unwrap(),
        Quantity::new(QuantityKind::Units, Decimal::parse("10").unwrap()),
        Venue::Exchange("XETR".into()),
        TradingSession::Continuous,
        OrderType::Market,
    );
    let document = mt502::write(&order).unwrap();
    let listed = MockSecuritiesOrder::new(fixtures::iban(DEPOT_IBAN), "WPO-1", SecuritiesOrderStatus::Accepted)
        .document(document);
    let scenario = with_depot().securities_order(listed).order_copies_allowed(true);
    let (_mock, mut bank) = logged_in::<F>(scenario);
    let depot = depot(&bank);
    let step = bank.securities_orders(&fixtures::credentials(), &depot);
    let (reply, _) = finish_counting(&mut bank, step);
    let [state] = reply.value().as_slice() else { panic!("one order") };
    let copy = state.order_copy().expect("a copy of the order");
    let read = bridge::read_order_copies(copy, &Limits::default()).unwrap();
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    let [copy] = read.value.as_slice() else { panic!("one copy") };
    assert_eq!((copy.side(), copy.security().isin()), (Side::Buy, Some("DE0005140008")));
}

fn nothing_is_sent_without_a_login<F: Flavour>() {
    // Crate documentation, "The dialog": a request without a login fails
    // before anything is sent.
    let (mock, mut bank) = logged_in::<F>(with_depot());
    let depot = depot(&bank);
    bank.logout(&fixtures::credentials()).unwrap();
    let sent = flow::messages(&mock);
    let error = bank.holdings(&fixtures::credentials(), &depot).unwrap_err();
    assert!(matches!(error, Error::NotLoggedIn), "{error:?}");
    assert_eq!(flow::messages(&mock), sent);
}

/// An order the application builds from typed values, placed with the
/// protocol library's operation (module `securities`, "Why no orders from
/// plain fields"): `kontofux-fints-formats` writes the MT 502 "(erweitert)"
/// [Datenformate C.1.2] and the bridge makes it the `HKWPO` operation with
/// the same depot [Messages C.4.1.2.3 "Depot": "Das Feld muss identisch
/// sein mit dem Depotkonto im Feld B2:97A:"]; nothing is written by hand.
#[test]
fn an_order_written_from_typed_values_is_placed_with_the_protocol_library() {
    use kontofux_fints::blocking::Access;
    use kontofux_fints::sca::Step;
    use kontofux_fints_formats::securities::{
        Instrument, Order, OrderPrice, OrderType, Quantity, QuantityKind, Side, TradingSession, Validity, Venue,
    };
    use kontofux_fints_formats::{bridge, mt502};
    use kontofux_fints_testkit::bank::MockBank;
    use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};

    let mock = MockBank::new(with_depot());
    let mut access = Access::builder(mock.setup(), mock.clone())
        .state(crate::support::prepared(&mock))
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .build();
    let credentials = fixtures::credentials();
    if let Step::Challenge(_) = access.open(&credentials).expect("open") {
        panic!("the mock bank's login needs no TAN here");
    }
    let user = access.state().user().expect("the UPD arrived with the login");
    let depot_ref = user
        .accounts()
        .iter()
        .find(|account| account.permits(kontofux_fints::types::SegmentId::from_static("HKWPD")))
        .expect("a depot in the UPD")
        .reference()
        .clone();

    // The order as the user entered it: 10 pieces at XETRA, limit 25.50 EUR,
    // good for the day (codes the mock bank's HIWPOS allows).
    let safe = bridge::depot_account(&depot_ref).expect("the depot in national form");
    let limit = OrderPrice::Amount(eur("25.5"));
    let order = Order::new(
        Side::Buy,
        safe,
        Instrument::isin("DE0005140008").unwrap(),
        Quantity::new(QuantityKind::Units, Decimal::parse("10").unwrap()),
        Venue::Exchange("XETR".into()),
        TradingSession::Continuous,
        OrderType::Limit(limit),
    )
    .with_validity(Validity::Day, None);
    let document = mt502::write(&order).expect("the MT 502");
    let operation = bridge::securities_order(&depot_ref, &order).expect("the HKWPO operation");
    assert_eq!(operation.document(), document.as_slice());

    let mut step = access.execute(&credentials, operation).expect("the order");
    let receipt = loop {
        match step {
            Step::Done(reply) => break reply.into_value(),
            Step::Challenge(challenge) => step = access.resume(&credentials, flow::answer(challenge)).expect("resume"),
        }
    };

    let ledger = mock.ledger();
    let [executed] = ledger.executed() else { panic!("one order executed, got {}", ledger.executed().len()) };
    assert_eq!((executed.transaction(), executed.document()), (Transaction::SecuritiesOrder, document.as_slice()));
    let text: String = document.iter().map(|&byte| char::from(byte)).collect();
    assert!(text.contains("\r\n:97A::SAFE//00000000/9900000001\r\n"), "{text:?}");
    assert_eq!(receipt.status(), Some(SecuritiesOrderStatus::Recorded));
}

/// A depot of the order that is not the depot of the segment is refused
/// before anything is sent [Messages C.4.1.2.3 "Depot"].
#[test]
fn an_order_for_another_depot_than_the_segments_is_refused() {
    use kontofux_fints::types::{AccountRef, BankCode};
    use kontofux_fints_formats::securities::{
        DepotAccount, Instrument, Order, OrderType, Quantity, QuantityKind, Side, TradingSession, Venue,
    };
    use kontofux_fints_formats::{WriteError, bridge};

    let depot_ref = AccountRef::sepa(fixtures::iban(DEPOT_IBAN), None)
        .with_national("9900000001", None, BankCode::germany("00000000").unwrap())
        .unwrap();
    let order = Order::new(
        Side::Sell,
        DepotAccount::new("00000000", "9900000002"),
        Instrument::wkn("514000").unwrap(),
        Quantity::new(QuantityKind::Units, Decimal::parse("1").unwrap()),
        Venue::Exchange("XETR".into()),
        TradingSession::Continuous,
        OrderType::Market,
    );
    let refused = bridge::securities_order(&depot_ref, &order).map(|_| ());
    assert_eq!(refused, Err(WriteError::Mismatch { field: ":97A::SAFE" }));
}
