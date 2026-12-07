//! MT 535, statement of holdings [Datenformate C.4]: every field of the
//! "Belegungsrichtlinien" (synthetic statements; the chapter's example
//! where it is kept locally), and the structured fields `:70E:` and
//! `:70C:`.

use kontofux_fints_formats::securities::{
    Continuation, ContractKind, CustodyType, HoldingsStatement, Position, PriceKind, PriceSourceKind, PriceValue,
    SubBalanceKind,
};
use kontofux_fints_formats::{Amount, Currency};

use super::{at, day, dec, face, message, money, read535, read535_bytes, units};
use crate::support::{date, spec_vector};

fn only(path: &str) -> HoldingsStatement {
    let mut statements = read535(path).value;
    assert_eq!(statements.len(), 1, "{path}");
    statements.remove(0)
}

/// The one statement of the chapter's example, if it is kept locally.
fn example() -> Option<HoldingsStatement> {
    let mut statements = read535_bytes(&spec_vector(EXAMPLE)?).unwrap().value;
    assert_eq!(statements.len(), 1);
    Some(statements.remove(0))
}

/// The example of [Datenformate C.4], local-only.
const EXAMPLE: &str = "mt535/spec_example.sta";

#[test]
fn the_general_information_is_read() {
    // [Datenformate C.4] sequence A: ":28E:" "ONLY = Einzige Seite",
    // ":13A::STAT//", ":98C::PREP//", ":98A::STAT//", ":97A::SAFE//",
    // ":17B::ACTI//Y".
    let read = read535("mt535/statement.sta");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let statement = only("mt535/statement.sta");
    let pagination = statement.pagination().unwrap();
    assert_eq!((pagination.page(), pagination.continuation()), (1, Continuation::Only));
    assert_eq!(statement.number(), Some("012"));
    assert_eq!(statement.prepared(), Some(at(2026, 11, 30, (18, 30, 0))));
    assert_eq!(statement.as_of(), Some(day(2026, 11, 30)));
    assert_eq!((statement.depot().bank_code(), statement.depot().number()), (Some("12345678"), "9900000001"));
    assert!(statement.has_holdings());
    assert_eq!(statement.positions().len(), 3);
}

#[test]
fn shares_with_a_pending_delivery_are_the_available_minus_the_delivery() {
    // [Datenformate C.4] B:93B: the total, B1:93C: "PEND" with "NAVL" and
    // a negative quantity, ":94C::SAFE//", ":90B::MRKT//ACTU/", the price
    // source and its date, one ":19A::HOLD//".
    let statement = only("mt535/statement.sta");
    let shares = position(&statement, 0);
    assert_eq!((shares.security().isin(), shares.security().wkn()), (Some("DE000TEST005"), Some("TEST05")));
    assert_eq!(shares.security().description_lines(), ["Beispiel Technik AG"]);
    let price = shares.price().unwrap();
    assert_eq!((price.kind(), price.value()), (PriceKind::Market, PriceValue::Amount(money("18.9", "EUR"))));
    assert_eq!((price.source(), price.market()), (Some(PriceSourceKind::LocalMarket), Some("XETR")));
    assert_eq!(price.quoted(), Some(day(2026, 11, 30)));
    assert_eq!(shares.total(), units("120"));
    let kinds: Vec<_> = shares.sub_balances().iter().map(|sub| (sub.kind(), sub.available(), sub.quantity())).collect();
    assert_eq!(
        kinds,
        [(SubBalanceKind::TotalAvailable, true, units("150")), (SubBalanceKind::PendingDelivery, false, units("-30"))]
    );
    assert_eq!(shares.sub_balances()[1].safekeeping_country(), Some("DE"));
    assert_eq!(shares.market_values(), [money("2268", "EUR")]);
    assert!(shares.accrued_interest().is_empty() && shares.exchange_rate().is_none());
}

#[test]
fn the_position_details_of_shares_are_structured() {
    // [Datenformate C.4] "Strukturierte Belegung des Feldes :70E:" "bei
    // Aktien": line 1 kind, type, industry, country, purchase date; line 2
    // cost price and its currency.
    let statement = only("mt535/statement.sta");
    let details = position(&statement, 0).details().unwrap();
    assert_eq!(details.currency_or_kind(), Some("STK"));
    assert_eq!((details.security_type(), details.industry()), (Some("111"), Some("00081")));
    assert_eq!(details.issuer_country(), Some("DE"));
    assert_eq!((details.purchase_date(), details.maturity()), (Some(date(2026, 11, 11)), None));
    assert_eq!((details.cost_price(), details.cost_price_currency()), (Some(dec("18.42")), Some(Currency::EUR)));
    assert_eq!((details.interest_rate(), details.contract()), (None, None));
}

#[test]
fn a_foreign_bond_has_values_and_interest_in_two_currencies() {
    // [Datenformate C.4] face amount, ":90A::MRKT//PRCT/", "BLOK",
    // ":99A::DAAC//", two ":19A::HOLD//" and two ":19A::ACRU//",
    // ":92B::EXCH//"; `:70C:` with "Verwahrart" 4 and "Sperre bis".
    let statement = only("mt535/statement.sta");
    let bond = position(&statement, 1);
    assert_eq!((bond.security().isin(), bond.security().wkn()), (Some("XS000TEST002"), None));
    assert_eq!(bond.security().description(), "Beispiel Finance 4,25% 2024(2031) USD-Tranche");
    assert_eq!(bond.price().unwrap().value(), PriceValue::Percent(dec("98.25")));
    assert_eq!(bond.total(), face("8000"));
    let blocked = &bond.sub_balances()[1];
    assert_eq!(
        (blocked.kind(), blocked.available(), blocked.quantity()),
        (SubBalanceKind::Blocked, false, face("3000"))
    );
    let details = blocked.details().unwrap();
    assert_eq!((details.custody(), details.location()), (Some(CustodyType::SecuritiesAccount), Some("Luxemburg")));
    assert_eq!(details.blocked_until(), Some(date(2027, 3, 31)));
    assert_eq!(bond.accrued_days(), Some(89));
    assert_eq!(bond.market_values(), [money("7309.8", "EUR"), money("7860", "USD")]);
    assert_eq!(bond.accrued_interest(), [money("78.18", "EUR"), money("84.06", "USD")]);
    let rate = bond.exchange_rate().unwrap();
    assert_eq!((rate.from().as_str(), rate.to(), rate.rate()), ("USD", Currency::EUR, dec("0.93")));
    let bond_details = bond.details().unwrap();
    assert_eq!((bond_details.currency_or_kind(), bond_details.maturity()), (Some("USD"), Some(date(2031, 3, 1))));
    assert_eq!((bond_details.cost_price(), bond_details.cost_price_currency()), (Some(dec("97.5")), None));
    assert_eq!(bond_details.interest_rate(), Some(dec("4.25")));
}

#[test]
fn the_total_value_is_the_sum_of_values_and_interest_in_its_currency() {
    // [Datenformate C.4] C:19A: "Summe der Beträge aus B:19A: (d.h. sowohl
    // Kurswerte als auch Stückzinsen)": 2268 + 7309,80 + 78,18 + 459.
    let statement = only("mt535/statement.sta");
    assert_eq!(statement.total_value(), Some(money("10114.98", "EUR")));
    let cents: i64 = statement
        .positions()
        .iter()
        .flat_map(|position| position.market_values().iter().chain(position.accrued_interest()))
        .filter(|value| value.currency == Currency::EUR)
        .map(|value| value.value.to_minor_units(2).unwrap())
        .sum();
    assert_eq!(cents, 1_011_498);
}

fn position(statement: &HoldingsStatement, index: usize) -> &Position {
    statement.positions().get(index).unwrap_or_else(|| panic!("no position {index}"))
}

#[test]
fn the_examples_general_information_is_read() {
    // [Datenformate C.4] sequence A: ":28E:1/ONLY", ":13A::STAT//004",
    // ":98C::PREP//19990530120538", ":98A::STAT//19990529",
    // ":97A::SAFE//10020030/1234567", ":17B::ACTI//Y".
    let Some(statement) = example() else { return };
    let pagination = statement.pagination().unwrap();
    assert_eq!((pagination.page(), pagination.continuation()), (1, Continuation::Only));
    assert_eq!(statement.number(), Some("004"));
    assert_eq!(statement.prepared(), Some(at(1999, 5, 30, (12, 5, 38))));
    assert_eq!(statement.as_of(), Some(day(1999, 5, 29)));
    assert_eq!((statement.depot().bank_code(), statement.depot().number()), (Some("10020030"), "1234567"));
    assert!(statement.has_holdings());
    assert_eq!(statement.positions().len(), 3);
}

#[test]
fn the_examples_first_position_is_one_hundred_shares() {
    // [Datenformate C.4] "Bei der ersten Depotposition (Mustermann AG
    // Stammaktien) liegt ein Bestand von 100 Stück vor."
    let Some(statement) = example() else { return };
    let first = position(&statement, 0);
    assert_eq!(first.security().isin(), Some("DE0123456789"));
    assert_eq!(first.security().wkn(), Some("123456"));
    assert_eq!(first.security().description_lines(), ["Mustermann AG, Stammaktien"]);
    let price = first.price().unwrap();
    assert_eq!((price.kind(), price.value()), (PriceKind::Market, PriceValue::Amount(money("52.7", "EUR"))));
    assert_eq!((price.source(), price.market()), (Some(PriceSourceKind::LocalMarket), Some("XFRA")));
    assert_eq!(price.quoted(), Some(day(1999, 5, 29)));
    assert_eq!(first.total(), units("100"));
    let [sub] = first.sub_balances() else { panic!("one sub-balance expected") };
    assert_eq!((sub.kind(), sub.available(), sub.quantity()), (SubBalanceKind::TotalAvailable, true, units("100")));
    assert_eq!(sub.safekeeping_country(), Some("DE"));
    assert_eq!(first.market_values(), [money("5270", "EUR")]);
    assert!(first.accrued_interest().is_empty() && first.exchange_rate().is_none());
}

#[test]
fn the_examples_position_details_of_field_70e_are_structured() {
    // [Datenformate C.4] "Strukturierte Belegung des Feldes :70E:", example
    // "bei Aktien": "1STK+511+00081+DE+19990815" / "268,5+EUR".
    let Some(statement) = example() else { return };
    let details = position(&statement, 0).details().unwrap();
    assert_eq!(details.currency_or_kind(), Some("STK"));
    assert_eq!((details.security_type(), details.industry()), (Some("511"), Some("00081")));
    assert_eq!(details.issuer_country(), Some("DE"));
    assert_eq!((details.purchase_date(), details.maturity()), (Some(date(1999, 8, 15)), None));
    assert_eq!((details.cost_price(), details.cost_price_currency()), (Some(dec("68.5")), Some(Currency::EUR)));
    assert_eq!((details.interest_rate(), details.contract()), (None, None));
}

#[test]
fn the_examples_pending_delivery_is_a_negative_sub_balance() {
    // [Datenformate C.4] "Die zweite Position … setzt sich aus einem
    // Guthaben von 130 Stück und einem schwebenden Abgang von 30 Stück zu
    // einem Saldo von 100 Stück zusammen": ":93C::PEND//UNIT/NAVL/N30,".
    let Some(statement) = example() else { return };
    let second = position(&statement, 1);
    assert_eq!(second.total(), units("100"));
    let kinds: Vec<_> = second.sub_balances().iter().map(|sub| (sub.kind(), sub.available(), sub.quantity())).collect();
    assert_eq!(
        kinds,
        [(SubBalanceKind::TotalAvailable, true, units("130")), (SubBalanceKind::PendingDelivery, false, units("-30"))]
    );
}

#[test]
fn the_examples_bond_is_a_face_amount_with_a_percent_price_and_values_in_two_currencies() {
    // [Datenformate C.4] third position: 10.000 AUD face amount, 2.500
    // blocked; ":90A::MRKT//PRCT/105,", ":99A::DAAC//004", two ":19A::HOLD//"
    // and two ":19A::ACRU//", ":92B::EXCH//AUD/EUR/0,59949".
    let Some(statement) = example() else { return };
    let bond = position(&statement, 2);
    assert_eq!((bond.security().isin(), bond.security().wkn()), (Some("AU9876543210"), None));
    assert_eq!(bond.security().description_lines(), ["Australian Domestic Bonds", "1993 (2003) Ser. 10"]);
    assert_eq!(bond.security().description(), "Australian Domestic Bonds 1993 (2003) Ser. 10");
    assert_eq!(bond.price().unwrap().value(), PriceValue::Percent(dec("105")));
    assert_eq!(bond.total(), face("10000"));
    let blocked = &bond.sub_balances()[1];
    assert_eq!(
        (blocked.kind(), blocked.available(), blocked.quantity()),
        (SubBalanceKind::Blocked, false, face("2500"))
    );
    assert_eq!(bond.accrued_days(), Some(4));
    assert_eq!(bond.market_values(), [money("6294.65", "EUR"), money("10500", "AUD")]);
    assert_eq!(bond.accrued_interest(), [money("1.72", "EUR"), money("2.87", "AUD")]);
    let rate = bond.exchange_rate().unwrap();
    assert_eq!((rate.from().as_str(), rate.to(), rate.rate()), ("AUD", Currency::EUR, dec("0.59949")));
}

#[test]
fn the_examples_bond_details_have_a_maturity_a_percent_cost_price_and_a_rate() {
    // [Datenformate C.4] "bei Renten": line 1 with "Fälligkeitsdatum", line
    // 2 "Einstandspreis" as a percentage (no currency) and "Zinssatz".
    let Some(statement) = example() else { return };
    let details = position(&statement, 2).details().unwrap();
    assert_eq!(details.currency_or_kind(), Some("AUD"));
    assert_eq!(details.maturity(), Some(date(2003, 12, 31)));
    assert_eq!((details.cost_price(), details.cost_price_currency()), (Some(dec("99.75")), None));
    assert_eq!(details.interest_rate(), Some(dec("6.25")));
}

#[test]
fn the_examples_total_value_is_the_sum_of_the_values_in_its_currency() {
    // [Datenformate C.4] C:19A: "Summe der Beträge aus B:19A: (d.h. sowohl
    // Kurswerte als auch Stückzinsen)": 5270 + 5460 + 6294,65 + 1,72.
    let Some(example) = spec_vector(EXAMPLE) else { return };
    let read = read535_bytes(&example).unwrap();
    let statement = &read.value[0];
    assert_eq!(statement.total_value(), Some(money("17026.37", "EUR")));
    let euro: Vec<Amount> = statement
        .positions()
        .iter()
        .flat_map(|position| position.market_values().iter().chain(position.accrued_interest()))
        .filter(|value| value.currency == Currency::EUR)
        .copied()
        .collect();
    let cents: i64 = euro.iter().map(|value| value.value.to_minor_units(2).unwrap()).sum();
    assert_eq!(cents, 1_702_637);
}

#[test]
fn a_statement_over_two_messages_is_one_statement_per_page() {
    // [Datenformate C.4] ":28E:" "MORE = Zwischenseite (es folgen noch
    // Seiten)", "LAST = Letzte Seite"; [Datenformate C] "Eine Nachricht bzw.
    // Teilnachricht wird mit <CR><LF><-> abgeschlossen".
    let read = read535("mt535/holdings.sta");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let pages: Vec<_> = read.value.iter().map(|statement| statement.pagination().unwrap()).collect();
    assert_eq!(
        pages.iter().map(|page| (page.page(), page.continuation())).collect::<Vec<_>>(),
        [(1, Continuation::More), (2, Continuation::Last)]
    );
    assert_eq!(read.value[0].total_value(), None);
    assert_eq!(read.value[1].total_value(), Some(money("5668.34", "EUR")));
    assert_eq!(read.value[1].prepared(), None);
}

#[test]
fn a_price_may_carry_its_time_and_a_quantity_its_fraction() {
    // [Datenformate C.4] ":98a:" option C "Datum n 8, Uhrzeit n 6"; the
    // quantity is "d ..15", a decimal number with comma.
    let read = read535("mt535/holdings.sta");
    let shares = position(&read.value[0], 0);
    let price = shares.price().unwrap();
    assert_eq!((price.market(), price.quoted()), (Some("XETR"), Some(at(2026, 12, 3, (17, 30, 0)))));
    assert_eq!(shares.total(), units("25.5"));
    assert_eq!(read.value[0].prepared(), Some(at(2026, 12, 4, (12, 0, 0))));
}

#[test]
fn the_sub_balance_details_of_field_70c_are_structured() {
    // [Datenformate C.4] "Strukturierte Belegung des Feldes :70C:": line 1
    // "Depotschlüssel", line 2 "Verwahrart", "Lagerstelle", "Sperre bis",
    // lines 3 and 4 "Sperrvermerke/Zusatzvermerke der Bank".
    let read = read535("mt535/holdings.sta");
    let subs = position(&read.value[0], 0).sub_balances();
    let free = subs[0].details().unwrap();
    assert_eq!(free.depot_key(), Some("DK-0001"));
    assert_eq!(
        (free.custody(), free.location()),
        (Some(CustodyType::CollectiveSafeCustody), Some("Clearstream Frankfurt"))
    );
    assert_eq!((free.blocked_until(), free.notes().len()), (None, 0));
    let blocked = subs[1].details().unwrap();
    assert_eq!((subs[1].kind(), subs[1].available(), subs[1].quantity()), (SubBalanceKind::Blocked, false, units("5")));
    assert_eq!(blocked.blocked_until(), Some(date(2027, 6, 30)));
    assert_eq!(blocked.notes(), ["Verpfaendet fuer Darlehen"]);
}

#[test]
fn all_three_lines_of_field_70c_are_read() {
    // [Datenformate C.4] "Strukturierte Belegung des Feldes :70C:": a
    // depot key of 20 characters, custody, location and blocking date, a
    // note.
    let document = message(&[
        ":16R:GENL",
        ":28E:1/ONLY",
        ":20C::SEME//NONREF",
        ":23G:NEWM",
        ":98A::STAT//20261203",
        ":22F::STTY//CUST",
        ":97A::SAFE//12345678/9900000001",
        ":17B::ACTI//Y",
        ":16S:GENL",
        ":16R:FIN",
        ":35B:/DE/TEST01",
        ":93B::AGGR//UNIT/1,",
        ":16R:SUBBAL",
        ":93C::BLOK//UNIT/NAVL/1,",
        ":70C::SUBB//1KEY-2026-0000000077",
        "21+Wien+20280115",
        "3Sicherheit fuer Kredit 31-77",
        ":16S:SUBBAL",
        ":16S:FIN",
    ]);
    let read = read535_bytes(&document).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let details = read.value[0].positions()[0].sub_balances()[0].details().cloned().unwrap();
    assert_eq!(details.depot_key(), Some("KEY-2026-0000000077"));
    assert_eq!((details.custody(), details.location()), (Some(CustodyType::CollectiveSafeCustody), Some("Wien")));
    assert_eq!(details.blocked_until(), Some(date(2028, 1, 15)));
    assert_eq!(details.notes(), ["Sicherheit fuer Kredit 31-77"]);
}

#[test]
fn a_security_without_isin_is_named_by_its_wkn() {
    // [Datenformate C.4] ":35B:": "Wird keine ISIN verwendet, so ist „/DE/“
    // gefolgt von der deutschen Wertpapierkennnummer (WKN) anzugeben";
    // ":90B::INDC//" an indicative price.
    let read = read535("mt535/holdings.sta");
    let fund = position(&read.value[1], 1);
    assert_eq!((fund.security().isin(), fund.security().wkn()), (None, Some("TEST03")));
    assert_eq!(fund.security().description(), "Beispiel Weltfonds");
    let price = fund.price().unwrap();
    assert_eq!((price.kind(), price.value()), (PriceKind::Indicative, PriceValue::Amount(money("45.6789", "USD"))));
    assert_eq!((price.source(), price.quoted()), (None, None));
    assert_eq!(fund.total(), units("12.345"));
    assert_eq!(fund.market_values(), [money("531.47", "EUR"), money("563.91", "USD")]);
    assert_eq!(fund.exchange_rate().unwrap().rate(), dec("0.94248"));
}

#[test]
fn a_bond_position_keeps_its_interest_details() {
    let read = read535("mt535/holdings.sta");
    let bond = position(&read.value[1], 0);
    assert_eq!(bond.security().description_lines(), ["Beispiel Finance 4,25% 2024(2031)"]);
    assert_eq!(bond.price().unwrap().value(), PriceValue::Percent(dec("101.375")));
    assert_eq!((bond.total(), bond.accrued_days()), (face("5000"), Some(117)));
    assert_eq!(bond.accrued_interest(), [money("68.12", "EUR")]);
    let details = bond.details().unwrap();
    assert_eq!((details.purchase_date(), details.maturity()), (Some(date(2024, 3, 1)), Some(date(2031, 3, 1))));
    assert_eq!((details.cost_price(), details.interest_rate()), (Some(dec("99.5")), Some(dec("4.25"))));
}

#[test]
fn an_option_has_contract_details_in_lines_3_and_4() {
    // [Datenformate C.4] "bei Optionen": line 3 kind, expiry month,
    // version, contract size, symbol and the underlying's WKN; line 4 the
    // underlying's ISIN, the strike and its currency.
    let document = message(&[
        ":16R:GENL",
        ":28E:1/ONLY",
        ":20C::SEME//NONREF",
        ":23G:NEWM",
        ":98A::STAT//20261203",
        ":22F::STTY//CUST",
        ":97A::SAFE//12345678/9900000001",
        ":17B::ACTI//Y",
        ":16S:GENL",
        ":16R:FIN",
        ":35B:/DE/TEST04",
        ":93B::AGGR//UNIT/2,",
        ":16R:SUBBAL",
        ":93C::TAVI//UNIT/AVAI/2,",
        ":16S:SUBBAL",
        ":70E::HOLD//1KON+857+00170+DE+20260302+20270618",
        "2312,4+EUR",
        "3P+202706+2+100+BTX+TEST05",
        "4DE000TEST005+17,5+EUR",
        ":16S:FIN",
    ]);
    let read = read535_bytes(&document).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let details = read.value[0].positions()[0].details().cloned().unwrap();
    assert_eq!((details.currency_or_kind(), details.cost_price()), (Some("KON"), Some(dec("312.4"))));
    let contract = details.contract().unwrap();
    assert_eq!(
        (contract.kind(), contract.expiry(), contract.version()),
        (Some(ContractKind::Put), Some((2027, 6)), Some(2))
    );
    assert_eq!((contract.contract_size(), contract.symbol()), (Some(100), Some("BTX")));
    assert_eq!((contract.underlying_wkn(), contract.underlying_isin()), (Some("TEST05"), Some("DE000TEST005")));
    assert_eq!((contract.strike(), contract.strike_currency()), (Some(dec("17.5")), Some(Currency::EUR)));
}

#[test]
fn an_empty_depot_has_no_positions_and_no_total() {
    // [Datenformate C.4] ":17B::ACTI//": "„N“, wenn keine Depotbestände
    // vorhanden (dann muss Folge B ausgelassen werden)"; "Bei einem
    // unbewerteten Depotbestand wird Folge C nicht gesendet."
    let read = read535("mt535/empty.sta");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let statement = &read.value[0];
    assert!(!statement.has_holdings());
    assert!(statement.positions().is_empty());
    assert_eq!((statement.total_value(), statement.number()), (None, None));
    assert_eq!(statement.depot().number(), "9900000002");
}

#[test]
fn the_depot_number_is_not_in_debug_output() {
    // Personal data stays out of `Debug` (crate principles).
    let statement = only("mt535/empty.sta");
    let printed = format!("{statement:?}");
    assert!(!printed.contains("9900000002"), "{printed}");
}

#[test]
fn the_vector_of_the_spec_example_is_the_one_documented() {
    // Guards the local copy itself: CR LF framing, leading CR LF, end marker.
    let Some(bytes) = spec_vector(EXAMPLE) else { return };
    assert!(bytes.starts_with(b"\r\n:16R:GENL\r\n") && bytes.ends_with(b":16S:ADDINFO\r\n-"));
}
