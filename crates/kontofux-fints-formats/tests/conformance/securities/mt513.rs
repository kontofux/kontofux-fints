//! MT 513, the execution notice of an order [Datenformate C.2]: a purchase
//! without partial fills and a sale with three (synthetic; the chapter's
//! two examples where they are kept locally), the trade date in its three
//! options, and the checks between the fills and the confirmed quantity.

use kontofux_fints_formats::securities::{
    DealPriceKind, ExecutionNotice, IndicatorKind, NumberKind, PriceValue, Side, TradeCondition, TradeDate, TradeVenue,
};
use kontofux_fints_formats::{DiagnosticKind, Limits, Read, ReadError, mt513};

use super::{at, day, money, units};
use crate::support::{has_at, spec_vector, variant, vector};

fn read(document: &[u8]) -> Result<Read<Vec<ExecutionNotice>>, ReadError> {
    mt513::read(document, &Limits::default())
}

fn only(document: &[u8]) -> ExecutionNotice {
    let mut notices = read(document).unwrap().value;
    assert_eq!(notices.len(), 1);
    notices.remove(0)
}

#[test]
fn a_purchase_without_partial_fills_is_read() {
    // [Datenformate C.2] option C of `:98a::TRAD//`, the deal price, NET1,
    // a trade condition, the pieces, the security by WKN, C2 `FIA`.
    let notice = only(&vector("mt513/buy.sta"));
    assert_eq!(notice.prepared(), Some(at(2026, 11, 11, (14, 30, 5))));
    assert!(notice.partial_fills().is_empty() && notice.recap().is_none());
    let trade = notice.trade();
    assert_eq!(trade.traded(), TradeDate::At(at(2026, 11, 11, (14, 2, 12))));
    assert_eq!(trade.price(), PriceValue::Amount(money("18.42", "EUR")));
    assert_eq!(trade.venue(), Some(&TradeVenue::Exchange("XETR".into())));
    assert_eq!((trade.side(), trade.price_kind()), (Side::Buy, Some(DealPriceKind::Net)));
    assert_eq!(trade.condition(), Some(TradeCondition::ExDividend));
    assert_eq!(trade.quantity(), units("120"));
    assert_eq!((trade.security().isin(), trade.security().wkn()), (None, Some("TEST05")));
    assert_eq!(trade.attributes().unwrap().indicator(IndicatorKind::Form), Some("REGD"));
}

#[test]
fn the_parties_name_the_executing_bank_and_the_customers_accounts() {
    // [Datenformate C.2] C1 `CONFPRTY`: ":95R::INVE/DEBL/" BLZ,
    // ":97A::SAFE//" and ":97A::CASH//" "BLZ gefolgt von „/“ und der
    // Kontonummer".
    let notice = only(&vector("mt513/buy.sta"));
    let parties = notice.trade().parties();
    assert_eq!(parties.executing_bank(), "12345678");
    let depot = parties.depot().unwrap();
    assert_eq!((depot.bank_code(), depot.number()), (Some("12345678"), "9900000001"));
    assert_eq!(parties.cash_account().unwrap().number(), "9900000101");
}

#[test]
fn partial_fills_and_the_recap_are_read_in_order() {
    // [Datenformate C.2] B1 `PAFILL` per fill: 10 at 40, 20 at 41 and 10 at
    // 43 euro; B "ORDR" 100, "PREX" 25, "REMA" 35.
    let notice = only(&vector("mt513/partial_fills.sta"));
    let [first, second, third] = notice.partial_fills() else { panic!("three partial fills expected") };
    assert_eq!((first.quantity(), first.price()), (units("10"), PriceValue::Amount(money("40", "EUR"))));
    assert_eq!((first.traded(), first.price_kind()), (Some(at(2026, 11, 12, (9, 3, 1))), Some(DealPriceKind::Net)));
    assert_eq!(first.venue(), Some(&TradeVenue::Exchange("XETR".into())));
    assert_eq!((second.quantity(), second.traded()), (units("20"), Some(at(2026, 11, 12, (10, 15, 44)))));
    assert_eq!((third.quantity(), third.price()), (units("10"), PriceValue::Amount(money("43", "EUR"))));
    let recap = notice.recap().unwrap();
    assert_eq!(
        (recap.ordered(), recap.previously_executed(), recap.remaining()),
        (units("100"), units("25"), units("35"))
    );
}

#[test]
fn with_partial_fills_the_trade_has_their_sum_and_average() {
    // [Datenformate C.2] C: option A of `:98a::TRAD//` "falls
    // Teilausführungen innerhalb eines Tages vorliegen"; ":36B::ADVI//"
    // "die Summe der Teilausführungen"; the price AVER (10 × 40 + 20 × 41 +
    // 10 × 43) / 40 = 41.25.
    let trade = only(&vector("mt513/partial_fills.sta")).trade().clone();
    assert_eq!(trade.traded(), TradeDate::At(day(2026, 11, 12)));
    assert_eq!(trade.price(), PriceValue::Amount(money("41.25", "EUR")));
    assert_eq!((trade.side(), trade.price_kind()), (Side::Sell, Some(DealPriceKind::Average)));
    assert_eq!((trade.condition(), trade.quantity()), (Some(TradeCondition::CumDividend), units("40")));
}

#[test]
fn the_security_and_its_numbers_are_read() {
    // [Datenformate C.2] `:35B:` "ISIN" with "/DE/" WKN and the description
    // in the lines after; C2 ":13B::COUP//"; C ":13B::CERT//".
    let trade = only(&vector("mt513/partial_fills.sta")).trade().clone();
    assert_eq!((trade.security().isin(), trade.security().wkn()), (Some("DE000TEST001"), Some("TEST01")));
    assert_eq!(trade.security().description_lines(), ["Beispiel AG Namensaktien"]);
    assert_eq!(trade.attributes().unwrap().numbers(), [(NumberKind::Coupon, "31".to_owned())]);
    assert_eq!(trade.certificates(), ["CERT-0042"]);
}

#[test]
fn the_examples_purchase_without_partial_fills_is_read() {
    // [Datenformate C.2] "Beispiel: Kauf ohne Teilausführung": option C of
    // `:98a::TRAD//`, the deal price, NET1, cum bonus, 50 pieces by WKN.
    let Some(example) = spec_vector("mt513/spec_buy.sta") else { return };
    let notice = only(&example);
    assert_eq!(notice.prepared(), Some(at(1999, 3, 5, (12, 20, 30))));
    assert!(notice.partial_fills().is_empty() && notice.recap().is_none());
    let trade = notice.trade();
    assert_eq!(trade.traded(), TradeDate::At(at(1999, 3, 2, (11, 20, 30))));
    assert_eq!(trade.price(), PriceValue::Amount(money("52.7", "EUR")));
    assert_eq!(trade.venue(), Some(&TradeVenue::Exchange("XFRA".into())));
    assert_eq!((trade.side(), trade.price_kind()), (Side::Buy, Some(DealPriceKind::Net)));
    assert_eq!(trade.condition(), Some(TradeCondition::CumBonus));
    assert_eq!(trade.quantity(), units("50"));
    assert_eq!((trade.security().isin(), trade.security().wkn()), (None, Some("123456")));
    let attributes = trade.attributes().unwrap();
    assert_eq!(attributes.indicator(IndicatorKind::Form), Some("BEAR"));
}

#[test]
fn the_parties_of_the_examples_purchase_are_read() {
    // [Datenformate C.2] C1 `CONFPRTY` of "Beispiel: Kauf ohne
    // Teilausführung".
    let Some(example) = spec_vector("mt513/spec_buy.sta") else { return };
    let notice = only(&example);
    let parties = notice.trade().parties();
    assert_eq!(parties.executing_bank(), "10020030");
    let depot = parties.depot().unwrap();
    assert_eq!((depot.bank_code(), depot.number()), (Some("10020030"), "1234567"));
    assert_eq!(parties.cash_account().unwrap().number(), "987654321");
}

#[test]
fn the_examples_partial_fills_and_recap_are_read_in_order() {
    // [Datenformate C.2] "Verkauf mit zwei Teilausführungen": B1 50 at 52
    // and 30 at 54 euro; B "ORDR" 300, "PREX" 120, "REMA" 100.
    let Some(example) = spec_vector("mt513/spec_partial_fills.sta") else { return };
    let notice = only(&example);
    let [first, second] = notice.partial_fills() else { panic!("two partial fills expected") };
    assert_eq!((first.quantity(), first.price()), (units("50"), PriceValue::Amount(money("52", "EUR"))));
    assert_eq!((first.traded(), first.price_kind()), (Some(at(1999, 3, 2, (11, 20, 30))), Some(DealPriceKind::Net)));
    assert_eq!(first.venue(), Some(&TradeVenue::Exchange("XFRA".into())));
    assert_eq!((second.quantity(), second.traded()), (units("30"), Some(at(1999, 3, 2, (11, 21, 1)))));
    let recap = notice.recap().unwrap();
    assert_eq!(
        (recap.ordered(), recap.previously_executed(), recap.remaining()),
        (units("300"), units("120"), units("100"))
    );
}

#[test]
fn the_examples_trade_has_the_sum_and_average_of_its_fills() {
    // [Datenformate C.2] "Verkauf mit zwei Teilausführungen": the price
    // AVER (50 × 52 + 30 × 54) / 80 = 52.75.
    let Some(example) = spec_vector("mt513/spec_partial_fills.sta") else { return };
    let trade = only(&example).trade().clone();
    assert_eq!(trade.traded(), TradeDate::At(day(1999, 3, 2)));
    assert_eq!(trade.price(), PriceValue::Amount(money("52.75", "EUR")));
    assert_eq!((trade.side(), trade.price_kind()), (Side::Sell, Some(DealPriceKind::Average)));
    assert_eq!((trade.condition(), trade.quantity()), (Some(TradeCondition::CumCoupon), units("80")));
}

#[test]
fn the_examples_security_and_its_numbers_are_read() {
    // [Datenformate C.2] "Verkauf mit zwei Teilausführungen": `:35B:`,
    // ":13B::COUP//", ":13B::CERT//".
    let Some(example) = spec_vector("mt513/spec_partial_fills.sta") else { return };
    let trade = only(&example).trade().clone();
    assert_eq!((trade.security().isin(), trade.security().wkn()), (Some("DE0123456789"), Some("123456")));
    assert_eq!(trade.security().description_lines(), ["Mustermann AG, Stammaktien"]);
    assert_eq!(trade.attributes().unwrap().numbers(), [(NumberKind::Coupon, "1234567".to_owned())]);
    assert_eq!(trade.certificates(), ["1234567890"]);
}

#[test]
fn fills_on_several_days_have_no_single_trade_date() {
    // [Datenformate C.2] `:98a::TRAD//` option B ":98B::TRAD//VARI" "falls
    // Teilausführungen an mehreren Tagen vorliegen".
    let document = variant("mt513/partial_fills.sta", ":98A::TRAD//20261112", ":98B::TRAD//VARI");
    assert_eq!(only(&document).trade().traded(), TradeDate::VariousDays);
}

#[test]
fn an_advised_quantity_that_is_not_the_sum_of_the_fills_is_kept_and_reported() {
    // [Datenformate C.2] ":36B::ADVI//": "Wenn Teilausführungen vorliegen,
    // ist die Summe der Teilausführungen in Folge B anzugeben"; tolerated
    // as written (module documentation).
    let document = variant("mt513/partial_fills.sta", ":36B::ADVI//UNIT/40,", ":36B::ADVI//UNIT/30,");
    let read = read(&document).unwrap();
    assert_eq!(read.value[0].trade().quantity(), units("30"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":36B:"), "{:?}", read.diagnostics);
}

#[test]
fn a_recap_that_does_not_add_up_is_kept_and_reported() {
    // [Datenformate C.2] B: ordered = previously executed + this notice's
    // fills + remaining (100 = 25 + 40 + 35 in the vector).
    let document = variant("mt513/partial_fills.sta", ":36B::REMA//UNIT/35,", ":36B::REMA//UNIT/30,");
    let read = read(&document).unwrap();
    assert_eq!(read.value[0].recap().unwrap().remaining(), units("30"));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":36B:"), "{:?}", read.diagnostics);
}

#[test]
fn a_trade_without_its_side_is_malformed() {
    // [Datenformate C.2] C ":22H::BUSE//" status M: without it the notice
    // does not say what was traded.
    let document = variant("mt513/buy.sta", ":22H::BUSE//BUYI\r\n", "");
    match read(&document) {
        Err(ReadError::Malformed(location)) => assert!(location.field.contains(":22H:"), "{location:?}"),
        other => panic!("expected malformed, got {other:?}"),
    }
}
