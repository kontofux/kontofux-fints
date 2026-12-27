//! Securities through the bridge (feature `kontofux-fints`): an order
//! written from typed values becomes the protocol library's operation with
//! the depot and cash account of the user parameter data, and what a
//! receipt or order state carries is read by its format tag.

use kontofux_fints::payload::{Payload, PayloadFormat};
use kontofux_fints::types::{AccountRef, BankCode, Iban};
use kontofux_fints_formats::securities::{
    DepotAccount, Instrument, Order, OrderType, Quantity, QuantityKind, Side, TradingSession, Venue,
};
use kontofux_fints_formats::{Decimal, Limits, ReadError, WriteError, bridge, mt502, mt535};

use crate::support::{assert_send_sync, vector};

/// An account of the user parameter data with IBAN and national form.
fn account(number: &str) -> AccountRef {
    AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None)
        .with_national(number, None, BankCode::germany("10020030").unwrap())
        .unwrap()
}

/// A market order for the depot `1234567`.
fn order() -> Order {
    let depot = bridge::depot_account(&account("1234567")).unwrap();
    Order::new(
        Side::Buy,
        depot,
        Instrument::isin("DE0123456789").unwrap(),
        Quantity::new(QuantityKind::Units, Decimal::parse("100").unwrap()),
        Venue::Exchange("XFRA".into()),
        TradingSession::Auction,
        OrderType::Market,
    )
}

#[test]
fn an_order_becomes_the_operation_with_its_mt_502_and_depot() {
    let depot = account("1234567");
    let order = order();
    let operation = bridge::securities_order(&depot, &order).unwrap();
    assert_eq!(operation.document(), mt502::write(&order).unwrap().as_slice());
    assert_eq!(operation.depot(), &depot);
    assert_eq!(
        bridge::securities_order(&account("7654321"), &order).unwrap_err(),
        WriteError::Mismatch { field: ":97A::SAFE" }
    );
}

#[test]
fn the_clearing_account_of_the_segment_is_the_cash_account_of_the_order() {
    // [Messages C.4.1.2.3] "Verrechnungskonto": "Dieses muss identisch mit
    // dem Feld B2:97A:, Qualifier „CASH“, sein."
    let (depot, cash) = (account("1234567"), account("987654321"));
    let with_cash = order().with_cash_account(DepotAccount::new("10020030", "987654321"));
    let operation = bridge::securities_order_with_clearing_account(&depot, &cash, &with_cash).unwrap();
    assert!(String::from_utf8_lossy(operation.document()).contains("\r\n:97A::CASH//10020030/987654321\r\n"));
    let other = account("111");
    assert_eq!(
        bridge::securities_order_with_clearing_account(&depot, &other, &with_cash).unwrap_err(),
        WriteError::Mismatch { field: ":97A::CASH" }
    );
    assert_eq!(
        bridge::securities_order_with_clearing_account(&depot, &cash, &order()).unwrap_err(),
        WriteError::Missing { field: ":97A::CASH" }
    );
}

#[test]
fn confirmations_and_copies_are_read_by_their_format_tag() {
    let limits = Limits::default();
    let notice = Payload::new(PayloadFormat::Mt513, vector("mt513/buy.sta"));
    assert_eq!(bridge::read_execution_notices(&notice, &limits).unwrap().value.len(), 1);
    let settlement = Payload::new(PayloadFormat::Mt515, vector("mt515/buy.sta"));
    assert_eq!(bridge::read_settlements(&settlement, &limits).unwrap().value.len(), 1);
    let copy = Payload::new(PayloadFormat::Mt502, vector("mt502/copy_subscription.sta"));
    assert_eq!(bridge::read_order_copies(&copy, &limits).unwrap().value.len(), 1);
    assert_eq!(bridge::read_settlements(&notice, &limits), Err(ReadError::NotRecognised));
}

#[test]
fn the_securities_types_can_cross_threads() {
    use kontofux_fints_formats::securities::{
        ExecutionNotice, HoldingsStatement, OrderCopy, Settlement, TransactionStatement,
    };
    assert_send_sync::<HoldingsStatement>();
    assert_send_sync::<TransactionStatement>();
    assert_send_sync::<ExecutionNotice>();
    assert_send_sync::<Settlement>();
    assert_send_sync::<OrderCopy>();
    assert_send_sync::<Order>();
}

#[test]
fn holdings_joined_without_a_line_end_are_statements_of_their_own() {
    // [Datenformate C] a document begins with CR LF; left out between two,
    // the end of one and the start of the next are one line.
    let one = vector("mt535/holdings.sta");
    let one = one.trim_ascii();
    let alone = mt535::read(one, &Limits::default()).unwrap();
    let joined = [one, one].concat();
    assert!(joined.windows(10).any(|text| text == b"-:16R:GENL"));

    let read = mt535::read(&joined, &Limits::default()).unwrap();

    assert_eq!(read.value, [alone.value.clone(), alone.value].concat());
}
