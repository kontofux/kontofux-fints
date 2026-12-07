//! MT 515, the settlement of an order [Datenformate C.3]: shares bought on
//! Xetra and a dollar bond sold in Luxembourg (synthetic; the chapter's two
//! examples where they are kept locally), signs, the blocks of amounts with
//! their conversions, and the executing bank in option Q.

use kontofux_fints_formats::securities::{
    AmountKind, AttributeDateKind, IndicatorKind, NumberKind, PriceValue, RateKind, Settlement, Side, TradeDate,
    TradeVenue,
};
use kontofux_fints_formats::{Currency, Decimal, DiagnosticKind, Limits, Read, ReadError, mt515};

use super::{at, dec, face, money, units};
use crate::support::{date, has, spec_vector, variant, vector};

fn read(document: &[u8]) -> Result<Read<Vec<Settlement>>, ReadError> {
    mt515::read(document, &Limits::default())
}

fn only(path: &str) -> Settlement {
    only_of(&vector(path))
}

fn only_of(document: &[u8]) -> Settlement {
    let mut settlements = read(document).unwrap().value;
    assert_eq!(settlements.len(), 1);
    settlements.remove(0)
}

#[test]
fn a_purchase_is_settled_with_its_charges() {
    // [Datenformate C.3] ":98C::SETT//", ":19A::SETT//" with "N" for a
    // debit, the pieces by WKN with a description, C2 `FIA`.
    let read = read(&vector("mt515/buy.sta")).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let settlement = only("mt515/buy.sta");
    assert_eq!(settlement.prepared(), Some(at(2026, 11, 11, (18, 0, 0))));
    assert_eq!(settlement.settled(), at(2026, 11, 13, (9, 0, 0)));
    assert_eq!(settlement.total(), money("-2223.95", "EUR"));
    let trade = settlement.trade();
    assert_eq!(trade.traded(), TradeDate::At(at(2026, 11, 11, (14, 2, 12))));
    assert_eq!((trade.side(), trade.quantity()), (Side::Buy, units("120")));
    assert_eq!(trade.price(), PriceValue::Amount(money("18.42", "EUR")));
    assert_eq!(trade.venue(), Some(&TradeVenue::Exchange("XETR".into())));
    assert_eq!(trade.security().wkn(), Some("TEST05"));
    assert_eq!(trade.security().description(), "Beispiel Technik AG");
    assert_eq!(trade.attributes().unwrap().indicator(IndicatorKind::Preference), Some("ORDN"));
}

#[test]
fn the_amounts_of_a_block_keep_their_qualifiers_and_signs() {
    // [Datenformate C.3] D3 `AMT`: "DEAL" Kurswert, "SPCN" Provision,
    // "REGF" Xetra-Entgelt, "MACO" Clearing; ":98A::VALU//".
    let settlement = only("mt515/buy.sta");
    let [block] = settlement.amounts() else { panic!("one block of amounts expected") };
    assert_eq!(
        block.amounts(),
        [
            (AmountKind::Deal, money("-2210.4", "EUR")),
            (AmountKind::Commission, money("-9.95", "EUR")),
            (AmountKind::XetraFee, money("-0.6", "EUR")),
            (AmountKind::Clearing, money("-3", "EUR")),
        ]
    );
    assert_eq!((block.value_date(), block.exchange_rate()), (Some(date(2026, 11, 13)), None));
}

#[test]
fn the_settlement_amount_is_the_deal_with_its_charges() {
    // [Datenformate C.3] C ":19A::SETT//" "inkl. Gebühren, Spesen etc.":
    // 2210.40 + 9.95 + 0.60 + 3.00 = 2223.95, all debits.
    let settlement = only("mt515/buy.sta");
    let [block] = settlement.amounts() else { panic!("one block of amounts expected") };
    let cents: i64 = block.amounts().iter().map(|(_, amount)| amount.value.to_minor_units(2).unwrap()).sum();
    assert_eq!(Some(cents), settlement.total().value.to_minor_units(2));
}

#[test]
fn a_bond_sold_abroad_converts_each_amount_in_a_block_of_its_own() {
    // [Datenformate C.3] "RESU" "Betrag der sich aus der
    // Währungsumrechnung ergibt", each with its rate; the charges in euro
    // in a block of their own.
    let settlement = only("mt515/bond_sale.sta");
    assert_eq!(settlement.total(), money("4597.59", "EUR"));
    let blocks = settlement.amounts();
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].amount(AmountKind::Deal), Some(money("4925", "USD")));
    assert_eq!(blocks[0].amount(AmountKind::Converted), Some(money("4580.25", "EUR")));
    let rate = blocks[0].exchange_rate().unwrap();
    assert_eq!((rate.from().as_str(), rate.to().as_str(), rate.rate()), ("USD", "EUR", dec("0.93")));
    assert_eq!(blocks[1].amount(AmountKind::AccruedInterest), Some(money("34.24", "USD")));
    assert_eq!(blocks[1].amount(AmountKind::Converted), Some(money("31.84", "EUR")));
    assert_eq!(blocks[2].amount(AmountKind::Commission), Some(money("-12.5", "EUR")));
    assert_eq!((blocks[2].exchange_rate(), blocks[2].value_date()), (None, Some(date(2026, 11, 20))));
}

#[test]
fn the_bonds_trade_and_attributes_are_read() {
    // [Datenformate C.3] ":90A::DEAL//PRCT/", ":99A::DAAC//", face amount,
    // two description lines, C2 MICO, PFRE, DENO, COUP and MATU dates,
    // INTR, the coupon number.
    let trade = only("mt515/bond_sale.sta").trade().clone();
    assert_eq!(trade.price(), PriceValue::Percent(dec("98.5")));
    assert_eq!((trade.accrued_days(), trade.venue()), (Some(57), Some(&TradeVenue::Exchange("XLUX".into()))));
    assert_eq!((trade.side(), trade.quantity()), (Side::Sell, face("5000")));
    assert_eq!(trade.security().description_lines(), ["Beispiel Finance 4,25% 2024(2031)", "USD-Tranche"]);
    let attributes = trade.attributes().unwrap();
    assert_eq!(attributes.indicator(IndicatorKind::InterestMethod), Some("A006"));
    assert_eq!(attributes.indicator(IndicatorKind::PaymentFrequency), Some("SEMI"));
    assert_eq!(attributes.denomination(), Some(Currency::new("USD").unwrap()));
    assert_eq!(
        attributes.dates(),
        [(AttributeDateKind::NextCoupon, date(2027, 3, 1)), (AttributeDateKind::Maturity, date(2031, 3, 1))]
    );
    assert_eq!(attributes.rates(), [(RateKind::Interest, Decimal::parse("4.25").unwrap())]);
    assert_eq!(attributes.numbers(), [(NumberKind::Coupon, "3".to_owned())]);
}

#[test]
fn the_executing_bank_in_option_q_is_read_and_reported() {
    // [Datenformate C.3] C1 defines ":95R::INVE/DEBL/"; the chapter's
    // second example writes ":95Q::INVE//" with the bank code. Read,
    // reported as a deviation.
    let document = variant("mt515/bond_sale.sta", ":95R::INVE/DEBL/12345678", ":95Q::INVE//12345678");
    let read = read(&document).unwrap();
    assert_eq!(read.value[0].trade().parties().executing_bank(), "12345678");
    assert!(has(&read.diagnostics, DiagnosticKind::Structure), "{:?}", read.diagnostics);
}

#[test]
fn the_examples_purchase_is_settled_with_its_charges() {
    // [Datenformate C.3] "Kauf von 50 Stammaktien der Mustermann AG zum
    // Kurs von 52,70 Euro in Frankfurt/Main": ":98C::SETT//", ":19A::SETT//
    // NEUR2666,49" ("N" nur wenn Betrag negativ), 50 pieces.
    let Some(example) = spec_vector("mt515/spec_buy.sta") else { return };
    let settlement = only_of(&example);
    assert_eq!(settlement.prepared(), Some(at(1999, 3, 5, (12, 20, 30))));
    assert_eq!(settlement.settled(), at(1999, 3, 3, (11, 20, 30)));
    assert_eq!(settlement.total(), money("-2666.49", "EUR"));
    let trade = settlement.trade();
    assert_eq!(trade.traded(), TradeDate::At(at(1999, 3, 2, (11, 20, 30))));
    assert_eq!((trade.side(), trade.quantity()), (Side::Buy, units("50")));
    assert_eq!(trade.price(), PriceValue::Amount(money("52.7", "EUR")));
    assert_eq!(trade.attributes().unwrap().indicator(IndicatorKind::Preference), Some("ORDN"));
}

#[test]
fn the_examples_amounts_keep_their_qualifiers_signs_and_conversion() {
    // [Datenformate C.3] D3 `AMT`: "DEAL" Kurswert, "SPCN" Provision,
    // "LOCO" Courtage, "MACO" Clearing, "OCMT" the settlement amount in
    // DEM; ":98A::VALU//", ":92B::EXCH//EUR/DEM/1,95583".
    let Some(example) = spec_vector("mt515/spec_buy.sta") else { return };
    let settlement = only_of(&example);
    let [block] = settlement.amounts() else { panic!("one block of amounts expected") };
    assert_eq!(
        block.amounts(),
        [
            (AmountKind::Deal, money("-2635", "EUR")),
            (AmountKind::Commission, money("-26.35", "EUR")),
            (AmountKind::LocalBroker, money("-2.64", "EUR")),
            (AmountKind::Clearing, money("-2.5", "EUR")),
            (AmountKind::SettlementConverted, money("-5215.2", "DEM")),
        ]
    );
    assert_eq!(block.value_date(), Some(date(1999, 3, 5)));
    let rate = block.exchange_rate().unwrap();
    assert_eq!((rate.from().as_str(), rate.to().as_str(), rate.rate()), ("EUR", "DEM", dec("1.95583")));
}

#[test]
fn the_examples_settlement_amount_is_the_deal_with_its_charges() {
    // [Datenformate C.3] C ":19A::SETT//" "inkl. Gebühren, Spesen etc.":
    // in the example 2635 + 26.35 + 2.64 + 2.5 = 2666.49, all debits.
    let Some(example) = spec_vector("mt515/spec_buy.sta") else { return };
    let settlement = only_of(&example);
    let [block] = settlement.amounts() else { panic!("one block of amounts expected") };
    let parts = [AmountKind::Deal, AmountKind::Commission, AmountKind::LocalBroker, AmountKind::Clearing];
    let cents: i64 = parts.iter().map(|kind| block.amount(*kind).unwrap().value.to_minor_units(2).unwrap()).sum();
    assert_eq!(Some(cents), settlement.total().value.to_minor_units(2));
}

#[test]
fn the_examples_bond_sold_abroad_converts_each_amount_in_a_block_of_its_own() {
    // [Datenformate C.3] "Verkauf von 10.000 Australische Dollar „Anleihe
    // Staat Australien, 6,25%“ … Abrechnungswährung ist Euro": "RESU" "Betrag
    // der sich aus der Währungsumrechnung ergibt", each with its rate.
    let Some(example) = spec_vector("mt515/spec_bond.sta") else { return };
    let settlement = only_of(&example);
    assert_eq!(settlement.total(), money("6296.9", "EUR"));
    let blocks = settlement.amounts();
    assert_eq!(blocks.len(), 4);
    assert_eq!(blocks[0].amount(AmountKind::Deal), Some(money("10500", "AUD")));
    assert_eq!(blocks[0].amount(AmountKind::Converted), Some(money("6294.65", "EUR")));
    assert_eq!(blocks[1].amount(AmountKind::AccruedInterest), Some(money("150", "AUD")));
    assert_eq!(blocks[2].amount(AmountKind::ExecutingBroker), Some(money("-15", "GBP")));
    let rate = blocks[2].exchange_rate().unwrap();
    assert_eq!((rate.from().as_str(), rate.to().as_str(), rate.rate()), ("EUR", "GBP", dec("0.6751")));
    assert_eq!(blocks[3].amount(AmountKind::SettlementConverted), Some(money("12315.67", "DEM")));
    assert_eq!(blocks[3].value_date(), Some(date(1999, 7, 1)));
}

#[test]
fn the_examples_bond_trade_and_attributes_are_read() {
    // [Datenformate C.3] ":90A::DEAL//PRCT/105,", ":99A::DAAC//090",
    // "XISE", face amount, C2 MICO, PFRE, DENO, COUP and MATU dates, INTR,
    // the coupon number.
    let Some(example) = spec_vector("mt515/spec_bond.sta") else { return };
    let trade = only_of(&example).trade().clone();
    assert_eq!(trade.price(), PriceValue::Percent(dec("105")));
    assert_eq!((trade.accrued_days(), trade.venue()), (Some(90), Some(&TradeVenue::Exchange("XISE".into()))));
    assert_eq!((trade.side(), trade.quantity()), (Side::Sell, face("10000")));
    assert_eq!(trade.security().description_lines(), ["Australian Domestic Bonds", "1993 (2003) SER. 10"]);
    let attributes = trade.attributes().unwrap();
    assert_eq!(attributes.indicator(IndicatorKind::InterestMethod), Some("A001"));
    assert_eq!(attributes.indicator(IndicatorKind::PaymentFrequency), Some("ANNU"));
    assert_eq!(attributes.denomination(), Some(Currency::new("AUD").unwrap()));
    assert_eq!(
        attributes.dates(),
        [(AttributeDateKind::NextCoupon, date(2000, 4, 1)), (AttributeDateKind::Maturity, date(2003, 4, 1))]
    );
    assert_eq!(attributes.rates(), [(RateKind::Interest, Decimal::parse("6.25").unwrap())]);
    assert_eq!(attributes.numbers(), [(NumberKind::Coupon, "7".to_owned())]);
}

#[test]
fn the_examples_executing_bank_in_option_q_is_read_and_reported() {
    // [Datenformate C.3] C1 defines ":95R::INVE/DEBL/"; its second example
    // writes ":95Q::INVE//10020030". Read, reported as a deviation.
    let Some(example) = spec_vector("mt515/spec_bond.sta") else { return };
    let read = read(&example).unwrap();
    assert_eq!(read.value[0].trade().parties().executing_bank(), "10020030");
    assert!(has(&read.diagnostics, DiagnosticKind::Structure), "{:?}", read.diagnostics);
}

#[test]
fn a_settlement_without_its_amount_is_malformed() {
    // [Datenformate C.3] C ":19A::SETT//" status M.
    let document = variant("mt515/buy.sta", ":19A::SETT//NEUR2223,95\r\n", "");
    match read(&document) {
        Err(ReadError::Malformed(location)) => assert!(location.field.contains(":19A:"), "{location:?}"),
        other => panic!("expected malformed, got {other:?}"),
    }
}
