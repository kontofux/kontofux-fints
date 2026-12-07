//! MT 502 "(erweitert)", SRG 2002, the securities order [Datenformate
//! C.1.2] with the rules of `HKWPO` [Messages C.4.1.2.3]: whole orders
//! written byte for byte (synthetic ones, and the chapter's examples where
//! they are kept locally), the prices of sequence B1 per kind of limit, the
//! sender code `ZEKR`, and what the writer refuses.

use kontofux_fints_formats::securities::{
    DepotAccount, Instrument, Order, OrderPrice, OrderType, Quantity, QuantityKind, Side, SpecialCondition,
    TradingSession, Validity, Venue,
};
use kontofux_fints_formats::{InvalidReason, InvalidValue, WriteError, mt502};

use super::{dec, face, money, units};
use crate::support::{date, spec_vector, vector};

fn depot() -> DepotAccount {
    DepotAccount::new("10020030", "1234567")
}

fn isin() -> Instrument {
    Instrument::isin("DE0123456789").unwrap()
}

/// An order of 100 pieces of the example's share at Frankfurt, auction.
fn order(side: Side, order_type: OrderType) -> Order {
    Order::new(side, depot(), isin(), units("100"), Venue::Exchange("XFRA".into()), TradingSession::Auction, order_type)
}

fn write(order: &Order) -> Vec<u8> {
    mt502::write(order).unwrap_or_else(|error| panic!("{error:?}"))
}

/// The written document as text (it is ISO 8859-1; the tests use ASCII
/// unless they say otherwise).
fn text(order: &Order) -> String {
    write(order).iter().map(|&byte| char::from(byte)).collect()
}

/// `fields` appear in the document as consecutive whole lines.
fn assert_lines(order: &Order, fields: &[&str]) {
    let document = text(order);
    let wanted = format!("\r\n{}\r\n", fields.join("\r\n"));
    assert!(document.contains(&wanted), "{wanted:?} not in {document:?}");
}

/// The fields `:90a:` of sequence B1, in order.
fn prices(order: &Order) -> Vec<String> {
    let document = text(order);
    document
        .split("\r\n")
        .filter(|line| line.starts_with(":90A:") || line.starts_with(":90B:"))
        .map(str::to_owned)
        .collect()
}

fn eur(value: &str) -> OrderPrice {
    OrderPrice::Amount(money(value, "EUR"))
}

fn percent(value: &str) -> OrderPrice {
    OrderPrice::Percent(dec(value))
}

#[test]
fn a_purchase_at_market_by_wkn_is_written_byte_for_byte() {
    // [Datenformate C.1.2] sequences A and B in the chapter's order, a
    // market order without B1, the security by "/DE/" and WKN, with the
    // leading CR LF and the closing CR LF `-` of [Datenformate C]
    // "Allgemeine Syntaxvereinbarungen".
    let order = Order::new(
        Side::Buy,
        DepotAccount::new("12345678", "9900000001"),
        Instrument::wkn("TEST05").unwrap(),
        units("40"),
        Venue::Exchange("XSTU".into()),
        TradingSession::Continuous,
        OrderType::Market,
    )
    .with_contact("0711/5550142");
    assert_eq!(write(&order), vector("mt502/buy_market_wkn.sta"));
}

#[test]
fn a_stop_limit_sale_of_a_bond_is_written_byte_for_byte() {
    // [Datenformate C.1.2] face amount, LIMI before STOP in percent, the
    // order type followed by a special condition, GTHD with its date, cash
    // account, contact and depot key.
    let order = Order::new(
        Side::Sell,
        DepotAccount::new("12345678", "9900000001"),
        Instrument::isin("XS000TEST006").unwrap(),
        face("20000"),
        Venue::Exchange("XDUS".into()),
        TradingSession::Auction,
        OrderType::StopLimit { limit: percent("101.5"), stop: percent("100.25") },
    )
    .with_special(SpecialCondition::AllOrNone)
    .with_validity(Validity::ThroughDate, Some(date(2026, 3, 20)))
    .with_cash_account(DepotAccount::new("12345678", "9900000101"))
    .with_contact("Frau Beispiel")
    .with_depot_key("DK-0003");
    assert_eq!(write(&order), vector("mt502/sell_stop_limit_bond.sta"));
}

#[test]
fn the_examples_purchase_at_market_is_written_as_printed() {
    // [Datenformate C.1.2] "Einfaches Beispiel für Kauf eines
    // Aktienpapiers", with the leading CR LF and the closing CR LF `-` of
    // [Datenformate C] "Allgemeine Syntaxvereinbarungen".
    let Some(expected) = spec_vector("mt502/spec_buy_market.sta") else { return };
    let order = order(Side::Buy, OrderType::Market).with_contact("030/1234567");
    assert_eq!(write(&order), expected);
}

#[test]
fn the_examples_sale_of_a_bond_with_stop_limit_is_written_as_printed() {
    // [Datenformate C.1.2] "Beispiel für Verkauf eines Rentenpapiers mit
    // Angabe von Stop-Limit und Sonderbedingungen": face amount, WKN, LIMI
    // before STOP, CARE, GTHD with its date, cash account and depot key.
    let Some(expected) = spec_vector("mt502/spec_sell_stop_limit.sta") else { return };
    let order = Order::new(
        Side::Sell,
        depot(),
        Instrument::wkn("987654").unwrap(),
        face("50000"),
        Venue::Exchange("XFRA".into()),
        TradingSession::Continuous,
        OrderType::StopLimit { limit: percent("99.75"), stop: percent("97.25") },
    )
    .with_special(SpecialCondition::Carefully)
    .with_validity(Validity::ThroughDate, Some(date(1999, 3, 31)))
    .with_cash_account(DepotAccount::new("10020030", "987654321"))
    .with_contact("030/1234567")
    .with_depot_key("9876543210");
    assert_eq!(write(&order), expected);
}

#[test]
fn a_limit_in_an_amount_is_written_with_its_currency() {
    // [Datenformate C.1.2] B1 option B ":90B::LIMI//ACTU/" currency and
    // price, as in the example "Zeichnung einer Neuemission".
    let order = order(Side::Buy, OrderType::Limit(eur("52.7")));
    assert_lines(&order, &[":16R:PRIC", ":90B::LIMI//ACTU/EUR52,7", ":16S:PRIC", ":22H::BUSE//BUYI"]);
    assert_lines(&order, &[":22F::TOOR//LMTO"]);
}

#[test]
fn a_market_order_has_no_price_block() {
    // [Datenformate C.1.2] B1: "„MAKT“: Die Subfolge B1 darf nicht belegt
    // werden."
    assert!(!text(&order(Side::Sell, OrderType::Market)).contains(":16R:PRIC"));
}

#[test]
fn a_stop_order_puts_its_trigger_into_the_limit_block() {
    // [Datenformate C.1.2] B1: "„LMTO“, „STOP“, „MTLO“: Die Subfolge B1
    // muss mit dem Limitpreis (LIMI) … belegt werden"; the stop price block
    // "darf nur belegt werden, wenn … = „STLI“, „OCOO“, „TRST“".
    let order = order(Side::Sell, OrderType::Stop(eur("40")));
    assert_eq!(prices(&order), [":90B::LIMI//ACTU/EUR40,"]);
    assert_lines(&order, &[":22F::TOOR//STOP"]);
}

#[test]
fn one_cancels_other_writes_its_prices_in_the_chapters_positions() {
    // [Datenformate C.1.2] "Belegung der Preise in Subfolge B1 für OCOO und
    // TRST": "OCO mit Limit Verkauf und Stop-Loss-Market": position 1 leer,
    // 2 Stop-Loss, 3 Limit; "… und Stop-Loss-Limit": 1 Limit, 2, 3.
    let market = OrderType::OneCancelsOther { stop_limit: None, stop: eur("40"), limit: eur("60") };
    assert_eq!(prices(&order(Side::Sell, market)), [":90B::STOP//ACTU/EUR40,", ":90B::LIMI//ACTU/EUR60,"]);
    let limit = OrderType::OneCancelsOther { stop_limit: Some(eur("39.5")), stop: eur("40"), limit: eur("60") };
    let written = order(Side::Sell, limit);
    assert_eq!(prices(&written), [":90B::LIMI//ACTU/EUR39,5", ":90B::STOP//ACTU/EUR40,", ":90B::LIMI//ACTU/EUR60,"]);
    assert_lines(&written, &[":22F::TOOR/ZEKR/OCOO"]);
}

#[test]
fn a_trailing_stop_writes_trigger_and_distance() {
    // [Datenformate C.1.2] "Trailing Stop bei einer Stop-Market-Order":
    // position 1 leer, 2 Stop-Limit (Aktivierungslimit), 3 Trailingabstand
    // "als Prozentsatz oder Betrag".
    let trailing = OrderType::TrailingStop { limit_offset: None, stop: eur("40"), distance: percent("5") };
    let written = order(Side::Sell, trailing);
    assert_eq!(prices(&written), [":90B::STOP//ACTU/EUR40,", ":90A::LIMI//PRCT/5,"]);
    assert_lines(&written, &[":22F::TOOR/ZEKR/TRST"]);
}

#[test]
fn codes_outside_the_swift_standard_carry_the_sender_code_zekr() {
    // [Datenformate C.1.2] Sender-Code "„ZEKR“ (nur bei FREE)", "(nur bei
    // MTLO, OCOO, TRST und institutsindividuellen Codes)", "(nur bei ICEB,
    // XBST und institutsindividuellen Codes)", "(nur bei
    // institutsindividuellen Codes)"; empty for the standard codes.
    let base = |order_type| order(Side::Buy, order_type);
    let cases: [(Order, &str); 8] = [
        (base(OrderType::MarketToLimit(eur("10"))), ":22F::TOOR/ZEKR/MTLO"),
        (base(OrderType::BankSpecific { code: "ABCD".into(), limit: None }), ":22F::TOOR/ZEKR/ABCD"),
        (base(OrderType::Market).with_special(SpecialCondition::XetraBest), ":22F::TOOR/ZEKR/XBST"),
        (base(OrderType::Market).with_special(SpecialCondition::BankSpecific("WXYZ".into())), ":22F::TOOR/ZEKR/WXYZ"),
        (base(OrderType::Market).with_validity(Validity::BankSpecific("ULTI".into()), None), ":22F::TILI/ZEKR/ULTI"),
        (base(OrderType::Market).with_special(SpecialCondition::AllOrNone), ":22F::TOOR//ALNO"),
        (base(OrderType::Market).with_validity(Validity::Day, None), ":22F::TILI//GDAY"),
        (base(OrderType::Limit(eur("10"))), ":22F::TOOR//LMTO"),
    ];
    for (order, line) in cases {
        assert_lines(&order, &[line]);
    }
}

#[test]
fn best_execution_is_free_with_zekr_and_names_a_known_exchange() {
    // [Datenformate C.1.2] ":94B::TRAD/" "ZEKR" (nur bei FREE), "Bei FREE
    // wird das Feld nicht belegt"; [Messages C.4 "Best Execution", SRG
    // 2002]: with the exchange of the best-execution policy known "soll
    // bereits im Feld:94B: der Börsenplatz … zusammen mit dem Qualifier
    // „FREE“ eingestellt werden".
    let venue = |venue| {
        Order::new(Side::Buy, depot(), isin(), units("1"), venue, TradingSession::Continuous, OrderType::Market)
    };
    assert_lines(&venue(Venue::BestExecution(None)), &[":94B::TRAD/ZEKR/FREE"]);
    assert_lines(&venue(Venue::BestExecution(Some("XFRA".into()))), &[":94B::TRAD/ZEKR/FREE/XFRA"]);
    assert_lines(&venue(Venue::OverTheCounter(None)), &[":94B::TRAD//OTCO"]);
    assert_lines(&venue(Venue::OverTheCounter(Some("Tradegate".into()))), &[":94B::TRAD//OTCO/Tradegate"]);
}

#[test]
fn an_iceberg_order_names_its_peak_after_the_quantity() {
    // [Datenformate C.1.2] ":22F::TOOR/ZEKR/ICEB"; ":36B::MAXF//" "darf nur
    // bei Iceberg-Order (B:22F:TOOR = ICEB) belegt werden", after
    // ":36B::ORDR//" and before ":35B:".
    let peak = SpecialCondition::Iceberg { peak: units("10") };
    let order = order(Side::Buy, OrderType::Limit(eur("10"))).with_special(peak);
    assert_lines(&order, &[":22F::TOOR//LMTO", ":22F::TOOR/ZEKR/ICEB"]);
    assert_lines(&order, &[":36B::ORDR//UNIT/100,", ":36B::MAXF//UNIT/10,", ":35B:ISIN DE0123456789"]);
}

#[test]
fn good_through_date_needs_its_date_and_another_time_limit_may_have_one() {
    // [Datenformate C.1.2] B:98A: "Feld muss belegt werden, wenn
    // B:22F:TILI = „GTHD“. Ansonsten kann das Feld belegt werden, um den
    // Kundenwunsch eindeutig darzustellen."
    let without = order(Side::Buy, OrderType::Market).with_validity(Validity::ThroughDate, None);
    assert_eq!(mt502::write(&without), Err(WriteError::Missing { field: ":98A::EXPI" }));
    let month = order(Side::Buy, OrderType::Market).with_validity(Validity::Month, Some(date(2026, 12, 31)));
    assert_lines(&month, &[":22F::TILI//GTMO", ":22H::PAYM//APMT", ":98A::EXPI//20261231", ":16R:TRADPRTY"]);
}

#[test]
fn a_depot_key_on_a_purchase_is_refused() {
    // [Datenformate C.1.2] ":70C::SKDE//" "Depotschlüssel des zu
    // verkaufenden Wertpapiers (nur bei Verkäufen)".
    let order = order(Side::Buy, OrderType::Market).with_depot_key("1234");
    assert_eq!(mt502::write(&order), Err(WriteError::NotAllowed { field: ":70C::SKDE" }));
}

#[test]
fn numbers_have_a_decimal_comma_and_at_most_fifteen_characters() {
    // [Datenformate C] format `d`: "Ein Dezimalkomma ist Pflicht und in der
    // maximalen Länge enthalten", at least one digit before it; `d ..15`.
    let quantity = |value: &str| {
        Order::new(
            Side::Buy,
            depot(),
            isin(),
            units(value),
            Venue::Exchange("XFRA".into()),
            TradingSession::Auction,
            OrderType::Market,
        )
    };
    assert_lines(&quantity("0.5"), &[":36B::ORDR//UNIT/0,5"]);
    assert_lines(&quantity("12345678901234"), &[":36B::ORDR//UNIT/12345678901234,"]);
    assert_eq!(mt502::write(&quantity("123456789012345")), Err(WriteError::Amount));
}

#[test]
fn zero_or_negative_quantities_and_prices_are_refused() {
    // An order of nothing, or at a price of nothing, is no order; the
    // format has no sign for `:36B:` and `:90a:` [Datenformate C.1.2].
    let zero = Quantity::new(QuantityKind::Units, dec("0"));
    let order_of_nothing = Order::new(
        Side::Buy,
        depot(),
        isin(),
        zero,
        Venue::Exchange("XFRA".into()),
        TradingSession::Auction,
        OrderType::Market,
    );
    assert_eq!(mt502::write(&order_of_nothing), Err(WriteError::Amount));
    assert_eq!(mt502::write(&order(Side::Buy, OrderType::Limit(eur("-1")))), Err(WriteError::Amount));
}

#[test]
fn texts_outside_the_swift_character_set_are_refused_naming_the_field() {
    // [Datenformate C] "Zeichensatz": ISO 8859-1 without the control
    // characters; "Die geschweiften Klammern … dürfen aber nicht im Text
    // einer Nachricht … verwendet werden". `€` is not in ISO 8859-1.
    for contact in ["030{1}", "030 € 1"] {
        let refused = mt502::write(&order(Side::Buy, OrderType::Market).with_contact(contact));
        assert!(matches!(refused, Err(WriteError::InvalidCharacter { field: ":70C::PACO", .. })), "{refused:?}");
    }
}

#[test]
fn letters_of_iso_8859_1_are_written_as_iso_8859_1() {
    // [Datenformate C] "Der S.W.I.F.T.-Zeichensatz ist ein Subset von ISO
    // 8859" with its upper half: "ü" is the byte 0xFC.
    let order = order(Side::Buy, OrderType::Market).with_contact("Frau Müller");
    let written = write(&order);
    assert!(written.windows(11).any(|window| window == b"Frau M\xFCller"), "{written:?}");
}

#[test]
fn a_line_must_not_begin_with_a_colon_or_a_hyphen() {
    // [Datenformate C] "Der Inhalt eines Feldes darf am Anfang einer Zeile
    // nicht mit einem Doppelpunkt oder einem Bindestrich beginnen."
    for key in [":1234", "-1234"] {
        let refused = mt502::write(&order(Side::Sell, OrderType::Market).with_depot_key(key));
        assert!(matches!(refused, Err(WriteError::InvalidCharacter { field: ":70C::SKDE", .. })), "{refused:?}");
    }
}

#[test]
fn texts_longer_than_their_field_are_refused() {
    // [Datenformate C.1.2] ":70C::PACO//" `x ..35`, the name of an
    // off-exchange system `x ..30`.
    let phone = "0".repeat(36);
    let refused = mt502::write(&order(Side::Buy, OrderType::Market).with_contact(&phone));
    assert_eq!(refused, Err(WriteError::Length { field: ":70C::PACO", max: 35 }));
    let system = Venue::OverTheCounter(Some("S".repeat(31)));
    let off_exchange =
        Order::new(Side::Buy, depot(), isin(), units("1"), system, TradingSession::Auction, OrderType::Market);
    assert_eq!(mt502::write(&off_exchange), Err(WriteError::Length { field: ":94B::TRAD", max: 30 }));
}

#[test]
fn a_mic_or_bank_code_of_the_wrong_form_is_refused() {
    // [Datenformate C.1.2] the exchange "codiert als MIC" (four characters);
    // "ein institutsindividueller Code im Format a4".
    let exchange = |mic: &str| {
        Order::new(
            Side::Buy,
            depot(),
            isin(),
            units("1"),
            Venue::Exchange(mic.into()),
            TradingSession::Auction,
            OrderType::Market,
        )
    };
    assert_eq!(mt502::write(&exchange("XFR")), Err(WriteError::Code { field: ":94B::TRAD" }));
    let own = order(Side::Buy, OrderType::BankSpecific { code: "AB12".into(), limit: None });
    assert_eq!(mt502::write(&own), Err(WriteError::Code { field: ":22F::TOOR" }));
}

#[test]
fn a_security_is_named_by_isin_or_wkn_checked_for_form_only() {
    // [Datenformate C.1.2] `:35B:` "ISIN" `x ..12` or "/DE/" and the WKN;
    // the chapter's own ISINs (DE0123456789) do not have a valid check
    // digit, so the form is checked, not the check digit.
    assert!(Instrument::isin("DE0123456789").is_ok());
    for invalid in ["DE012345678", "de0123456789", "120123456789", "DE012345678X"] {
        assert_eq!(
            Instrument::isin(invalid),
            Err(InvalidValue::new("securities identification", InvalidReason::Malformed)),
            "{invalid}"
        );
    }
    assert!(Instrument::wkn("A1B2C3").is_ok());
    assert_eq!(Instrument::wkn("12345"), Err(InvalidValue::new("securities identification", InvalidReason::Malformed)));
}
