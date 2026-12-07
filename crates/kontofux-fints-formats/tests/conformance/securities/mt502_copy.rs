//! The copy of an order, MT 502 "(erweitert)" with `/COPY`, as the order
//! status (`HIWSO`) and the order history return it ([Messages C.4.2.2.3]
//! "Orderanzeigeinformation": "A:23G: Es ist „/COPY“ anzugeben";
//! [Datenformate C.1.2] `:23G:` "„/COPY“ (nur in den Geschäftsvorfällen
//! „Orderanzeige“ und „Orderhistorie“)"): whole orders as copies
//! (synthetic ones, and the chapter's examples where they are kept
//! locally), what a copy may have that an order may not, and every order
//! the writer writes read back as a copy.

use kontofux_fints_formats::securities::{
    DepotAccount, Instrument, Order, OrderCopy, OrderPrice, OrderTransaction, OrderType, Side, SpecialCondition,
    TradingSession, Validity, Venue,
};
use kontofux_fints_formats::{DiagnosticKind, Limits, Read, ReadError, mt502};

use super::{dec, face, message, money, units};
use crate::support::mutate::{files, mutants};
use crate::support::{date, has_at, replaced, spec_vector, variant, vector, vectors};

fn read(document: &[u8]) -> Result<Read<Vec<OrderCopy>>, ReadError> {
    mt502::read(document, &Limits::default())
}

/// The one copy of a clean document.
fn only(document: &[u8]) -> OrderCopy {
    let read = read(document).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let [copy] = <[OrderCopy; 1]>::try_from(read.value).unwrap();
    copy
}

/// An order of [Datenformate C.1.2] as the bank returns it: with `/COPY`.
fn as_copy(order: &[u8]) -> Vec<u8> {
    replaced(order, ":23G:NEWM\r\n", ":23G:NEWM/COPY\r\n")
}

fn eur(value: &str) -> OrderPrice {
    OrderPrice::Amount(money(value, "EUR"))
}

#[test]
fn a_purchase_at_market_by_wkn_is_read_as_a_copy() {
    // [Datenformate C.1.2] a market order without B1, the security by
    // "/DE/" and WKN, with "/COPY".
    let copy = only(&as_copy(&vector("mt502/buy_market_wkn.sta")));
    assert_eq!((copy.transaction(), copy.side()), (Some(OrderTransaction::Trade), Side::Buy));
    assert_eq!(copy.venue(), Some(&Venue::Exchange("XSTU".into())));
    assert_eq!((copy.session(), copy.order_type()), (Some(TradingSession::Continuous), Some(&OrderType::Market)));
    assert_eq!((copy.special(), copy.validity(), copy.expiry()), (None, None, None));
    assert_eq!(copy.account_bank(), Some("12345678"));
    assert_eq!(copy.depot(), &DepotAccount::new("12345678", "9900000001"));
    assert_eq!((copy.contact(), copy.depot_key(), copy.cash_account()), (Some("0711/5550142"), None, None));
    assert_eq!((copy.quantity(), copy.original_quantity()), (units("40"), None));
    assert_eq!((copy.security().isin(), copy.security().wkn()), (None, Some("TEST05")));
}

#[test]
fn a_stop_limit_sale_of_a_bond_is_read_as_a_copy() {
    // [Datenformate C.1.2] STLI with LIMI before STOP in percent, a special
    // condition, GTHD with its date, cash account and depot key.
    let copy = only(&as_copy(&vector("mt502/sell_stop_limit_bond.sta")));
    let stop_limit =
        OrderType::StopLimit { limit: OrderPrice::Percent(dec("101.5")), stop: OrderPrice::Percent(dec("100.25")) };
    assert_eq!((copy.side(), copy.order_type()), (Side::Sell, Some(&stop_limit)));
    assert_eq!((copy.session(), copy.special()), (Some(TradingSession::Auction), Some(&SpecialCondition::AllOrNone)));
    assert_eq!((copy.validity(), copy.expiry()), (Some(&Validity::ThroughDate), Some(date(2026, 3, 20))));
    assert_eq!(copy.cash_account(), Some(&DepotAccount::new("12345678", "9900000101")));
    assert_eq!((copy.contact(), copy.depot_key()), (Some("Frau Beispiel"), Some("DK-0003")));
    assert_eq!((copy.quantity(), copy.security().isin()), (face("20000"), Some("XS000TEST006")));
}

#[test]
fn the_examples_purchase_at_market_is_read_as_a_copy() {
    // [Datenformate C.1.2] "Einfaches Beispiel für Kauf eines
    // Aktienpapiers", with "/COPY".
    let Some(example) = spec_vector("mt502/spec_buy_market.sta") else { return };
    let copy = only(&as_copy(&example));
    assert_eq!((copy.transaction(), copy.side()), (Some(OrderTransaction::Trade), Side::Buy));
    assert_eq!(copy.venue(), Some(&Venue::Exchange("XFRA".into())));
    assert_eq!((copy.session(), copy.order_type()), (Some(TradingSession::Auction), Some(&OrderType::Market)));
    assert_eq!((copy.special(), copy.validity(), copy.expiry()), (None, None, None));
    assert_eq!(copy.account_bank(), Some("10020030"));
    assert_eq!(copy.depot(), &DepotAccount::new("10020030", "1234567"));
    assert_eq!((copy.contact(), copy.depot_key(), copy.cash_account()), (Some("030/1234567"), None, None));
    assert_eq!((copy.quantity(), copy.original_quantity()), (units("100"), None));
    assert_eq!((copy.security().isin(), copy.security().wkn()), (Some("DE0123456789"), None));
}

#[test]
fn the_examples_sale_with_stop_limit_is_read_as_a_copy() {
    // [Datenformate C.1.2] "Beispiel für Verkauf eines Rentenpapiers mit
    // Angabe von Stop-Limit und Sonderbedingungen": STLI with LIMI before
    // STOP, CARE, GTHD with its date, cash account and depot key.
    let Some(example) = spec_vector("mt502/spec_sell_stop_limit.sta") else { return };
    let copy = only(&as_copy(&example));
    let stop_limit =
        OrderType::StopLimit { limit: OrderPrice::Percent(dec("99.75")), stop: OrderPrice::Percent(dec("97.25")) };
    assert_eq!((copy.side(), copy.order_type()), (Side::Sell, Some(&stop_limit)));
    assert_eq!(
        (copy.session(), copy.special()),
        (Some(TradingSession::Continuous), Some(&SpecialCondition::Carefully))
    );
    assert_eq!((copy.validity(), copy.expiry()), (Some(&Validity::ThroughDate), Some(date(1999, 3, 31))));
    assert_eq!(copy.cash_account(), Some(&DepotAccount::new("10020030", "987654321")));
    assert_eq!(copy.depot_key(), Some("9876543210"));
    assert_eq!((copy.quantity(), copy.security().wkn()), (face("50000"), Some("987654")));
}

#[test]
fn a_subscription_has_its_incentive() {
    // [Datenformate C.1.2] "SUBS", ":94B::TRAD//OTCO", ":70C::INCE//" "Feld
    // darf nur bei Zeichnungen belegt werden" - which an order of HKWPO may
    // not carry, a copy may.
    let copy = only(&vector("mt502/copy_subscription.sta"));
    assert_eq!(copy.transaction(), Some(OrderTransaction::Subscription));
    assert_eq!((copy.venue(), copy.session()), (Some(&Venue::OverTheCounter(None)), Some(TradingSession::DirectTrade)));
    assert_eq!(copy.order_type(), Some(&OrderType::Limit(eur("99.8"))));
    assert_eq!((copy.validity(), copy.expiry()), (Some(&Validity::Month), None));
    assert_eq!(copy.cash_account(), Some(&DepotAccount::new("12345678", "9900000101")));
    assert_eq!(copy.incentive(), Some("7700112233"));
    assert_eq!((copy.quantity(), copy.security().isin()), (units("250"), Some("DE000TEST007")));
}

#[test]
fn the_examples_subscription_has_its_incentive() {
    // [Datenformate C.1.2] "Beispiel für Zeichnung einer Neuemission":
    // "SUBS", ":94B::TRAD//OTCO", ":70C::INCE//".
    let Some(example) = spec_vector("mt502/spec_copy_subscription.sta") else { return };
    let copy = only(&example);
    assert_eq!(copy.transaction(), Some(OrderTransaction::Subscription));
    assert_eq!(copy.venue(), Some(&Venue::OverTheCounter(None)));
    assert_eq!(copy.order_type(), Some(&OrderType::Limit(eur("52.7"))));
    assert_eq!(copy.incentive(), Some("12345678901234567890"));
    assert_eq!(copy.security().isin(), Some("DE9876543210"));
}

#[test]
fn a_copy_may_name_isin_wkn_description_deal_price_and_original_quantity() {
    // [Datenformate C.1.2] `:35B:` "Bei der Ordereinreichung darf im
    // Gegensatz zur Orderanzeige keine Bezeichnung angegeben werden" and
    // "nur entweder ISIN oder WKN"; B1 "DEAL" "Abschlusskurs (z.B. bei
    // Festpreisgeschäft)"; `:36B:` "ORDU" "Ursprungsmenge der Order".
    let document = message(&[
        ":16R:GENL",
        ":20C::SEME//NONREF",
        ":23G:NEWM/COPY",
        ":22F::TRTR//TRAD",
        ":16S:GENL",
        ":16R:ORDRDET",
        ":94B::TRAD//OTCO/AUSSERBOERSLICH",
        ":16R:PRIC",
        ":90B::DEAL//ACTU/EUR101,5",
        ":16S:PRIC",
        ":22H::BUSE//BUYI",
        ":22F::TRSE//DIHA",
        ":22F::TOOR//LMTO",
        ":22H::PAYM//APMT",
        ":16R:TRADPRTY",
        ":95R::INVE/DEBL/10020030",
        ":97A::SAFE//10020030/1234567",
        ":16S:TRADPRTY",
        ":36B::ORDR//UNIT/40,",
        ":36B::ORDU//UNIT/50,",
        ":35B:ISIN DE0123456789",
        "/DE/123456",
        "Mustermann AG, Stammaktien",
        ":16S:ORDRDET",
    ]);
    let copy = only(&document);
    assert_eq!(copy.deal_price(), Some(eur("101.5")));
    // "LIMI bzw. DEAL": a fixed-price order has its deal price, no limit.
    assert_eq!(copy.order_type(), None);
    assert_eq!((copy.quantity(), copy.original_quantity()), (units("40"), Some(units("50"))));
    let security = copy.security();
    assert_eq!((security.isin(), security.wkn()), (Some("DE0123456789"), Some("123456")));
    assert_eq!(security.description(), "Mustermann AG, Stammaktien");
}

/// Orders of every kind of limit, special condition and venue the writer
/// has.
fn orders() -> Vec<Order> {
    let depot = DepotAccount::new("10020030", "1234567");
    let order = |side, venue, order_type| {
        Order::new(
            side,
            depot.clone(),
            Instrument::isin("DE0123456789").unwrap(),
            units("100"),
            venue,
            TradingSession::Continuous,
            order_type,
        )
    };
    let xetra = || Venue::Exchange("XETR".into());
    vec![
        order(Side::Buy, xetra(), OrderType::Limit(eur("52.7"))).with_validity(Validity::Day, None),
        order(Side::Sell, xetra(), OrderType::Stop(eur("40"))).with_depot_key("DK-0001"),
        order(Side::Sell, xetra(), OrderType::MarketToLimit(eur("10"))).with_special(SpecialCondition::XetraBest),
        order(Side::Sell, xetra(), OrderType::OneCancelsOther { stop_limit: None, stop: eur("40"), limit: eur("60") }),
        order(
            Side::Sell,
            xetra(),
            OrderType::OneCancelsOther { stop_limit: Some(eur("39.5")), stop: eur("40"), limit: eur("60") },
        ),
        order(
            Side::Sell,
            xetra(),
            OrderType::TrailingStop {
                limit_offset: Some(OrderPrice::Percent(dec("1"))),
                stop: eur("40"),
                distance: OrderPrice::Percent(dec("5")),
            },
        ),
        order(
            Side::Buy,
            Venue::BestExecution(Some("XFRA".into())),
            OrderType::BankSpecific { code: "ABCD".into(), limit: Some(eur("10")) },
        )
        .with_validity(Validity::BankSpecific("ULTI".into()), Some(date(2026, 12, 31))),
        order(Side::Buy, Venue::OverTheCounter(Some("Tradegate".into())), OrderType::Market)
            .with_special(SpecialCondition::Iceberg { peak: units("10") })
            .with_cash_account(DepotAccount::new("10020030", "987654321"))
            .with_contact("Frau Müller"),
    ]
}

#[test]
fn every_order_the_writer_writes_reads_back_as_its_copy() {
    // The writer and the reader of copies follow the same chapter
    // [Datenformate C.1.2]: what one writes, the other reads, `/COPY` aside.
    for order in orders() {
        let written = mt502::write(&order).unwrap();
        let text: String = written.iter().map(|&byte| char::from(byte)).collect();
        let copy_text = text.replace(":23G:NEWM\r\n", ":23G:NEWM/COPY\r\n");
        let document: Vec<u8> = copy_text.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
        let copy = only(&document);
        assert_eq!(
            (copy.side(), copy.venue(), copy.session()),
            (order.side(), Some(order.venue()), Some(order.session()))
        );
        assert_eq!(copy.order_type(), Some(order.order_type()), "{order:?}");
        assert_eq!(copy.special(), order.special(), "{order:?}");
        assert_eq!((copy.validity(), copy.expiry()), order.validity().map_or((None, None), |(v, e)| (Some(v), e)));
        assert_eq!((copy.depot(), copy.cash_account()), (order.depot(), order.cash_account()));
        assert_eq!((copy.contact(), copy.depot_key()), (order.contact(), order.depot_key()));
        assert_eq!((copy.quantity(), copy.security().isin()), (order.quantity(), order.instrument().isin_code()));
    }
}

#[test]
fn a_message_without_copy_is_read_and_reported() {
    // The reader is for copies; an order as submitted is read the same way
    // and the missing "/COPY" reported.
    let read = read(&vector("mt502/buy_market_wkn.sta")).unwrap();
    assert_eq!(read.value.len(), 1);
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":23G:"), "{:?}", read.diagnostics);
}

#[test]
fn prices_that_do_not_fit_the_kind_of_limit_leave_it_absent() {
    // [Datenformate C.1.2] B1: "„MAKT“: Die Subfolge B1 darf nicht belegt
    // werden."
    let document = variant("mt502/copy_subscription.sta", ":22F::TOOR//LMTO", ":22F::TOOR//MAKT");
    let read = read(&document).unwrap();
    assert_eq!(read.value[0].order_type(), None);
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":22F::TOOR"), "{:?}", read.diagnostics);
}

#[test]
fn an_iceberg_needs_its_peak_and_a_peak_its_iceberg() {
    // [Datenformate C.1.2] `:36B::MAXF//` "darf nur bei Iceberg-Order
    // (B:22F:TOOR = ICEB) belegt werden".
    let iceberg =
        variant("mt502/copy_subscription.sta", ":22F::TOOR//LMTO", ":22F::TOOR//LMTO\r\n:22F::TOOR/ZEKR/ICEB");
    let without_peak = read(&iceberg).unwrap();
    assert_eq!(without_peak.value[0].special(), None);
    assert!(
        has_at(&without_peak.diagnostics, DiagnosticKind::MissingField, ":36B::MAXF"),
        "{:?}",
        without_peak.diagnostics
    );
    let peak = variant(
        "mt502/copy_subscription.sta",
        ":36B::ORDR//UNIT/250,",
        ":36B::ORDR//UNIT/250,\r\n:36B::MAXF//UNIT/10,",
    );
    let without_iceberg = read(&peak).unwrap();
    assert!(
        has_at(&without_iceberg.diagnostics, DiagnosticKind::Structure, ":36B::MAXF"),
        "{:?}",
        without_iceberg.diagnostics
    );
}

#[test]
fn what_gives_a_copy_its_meaning_must_be_there() {
    let path = "mt502/copy_subscription.sta";
    let cases = [
        (variant(path, ":22H::BUSE//BUYI\r\n", ""), ":22H::BUSE"),
        (variant(path, ":97A::SAFE//12345678/9900000001\r\n", ""), ":97A::SAFE"),
        (variant(path, ":36B::ORDR//UNIT/250,\r\n", ""), ":36B::ORDR"),
        (variant(path, ":35B:ISIN DE000TEST007\r\n", ""), ":35B:"),
        (String::from_utf8(vector(path)).unwrap().replace("ORDRDET", "ORDRDEX").into_bytes(), ":16R:ORDRDET"),
    ];
    for (document, field) in cases {
        match read(&document) {
            Err(ReadError::Malformed(location)) => assert!(location.field.contains(field), "{field}: {location:?}"),
            other => panic!("{field}: expected Malformed, got {other:?}"),
        }
    }
}

#[test]
fn accounts_contact_and_keys_are_not_in_debug_output() {
    // Personal data stays out of `Debug` (crate principles).
    let copy = only(&as_copy(&vector("mt502/sell_stop_limit_bond.sta")));
    let printed = format!("{copy:?}");
    for personal in ["9900000001", "9900000101", "Frau Beispiel", "DK-0003"] {
        assert!(!printed.contains(personal), "{personal} in {printed}");
    }
}

#[test]
fn mutated_copies_are_read_within_the_limits() {
    let corpus = files(&vectors().join("mt502"));
    let mut limits = Limits::default();
    limits.max_statements = 2;
    limits.max_diagnostics = 8;
    limits.max_text_len = 64;
    let mut read = 0;
    for input in mutants(&corpus, 17, 64) {
        if let Ok(copies) = mt502::read(&input, &limits) {
            assert!(copies.diagnostics.len() <= limits.max_diagnostics);
            assert!(copies.value.len() <= limits.max_statements);
            read += 1;
        }
    }
    assert!(read > 0, "no mutant was read: the test would prove nothing");
}
