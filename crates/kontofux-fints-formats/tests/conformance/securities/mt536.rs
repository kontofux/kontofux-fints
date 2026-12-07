//! MT 536, statement of transactions [Datenformate C.5]: every field of the
//! "Belegungsrichtlinien" (synthetic statements; the chapter's example
//! where it is kept locally).

use kontofux_fints_formats::securities::{
    BalanceTiming, Continuation, PriceValue, SecurityMovements, SettlementDirection, TransactionIndicator,
    TransactionStatement,
};
use kontofux_fints_formats::{Amount, DiagnosticKind};

use super::{at, day, dec, face, money, read536, read536_bytes, units};
use crate::support::{has_at, spec_vector, variant};

fn only(path: &str) -> TransactionStatement {
    let mut statements = read536(path).value;
    assert_eq!(statements.len(), 1, "{path}");
    statements.remove(0)
}

fn security(statement: &TransactionStatement, index: usize) -> &SecurityMovements {
    statement.securities().get(index).unwrap_or_else(|| panic!("no security {index}"))
}

/// The one statement of the chapter's example, if it is kept locally.
fn example() -> Option<TransactionStatement> {
    let mut statements = read536_bytes(&spec_vector("mt536/spec_example.sta")?).unwrap().value;
    assert_eq!(statements.len(), 1);
    Some(statements.remove(0))
}

#[test]
fn a_period_and_a_preparation_date_without_times_are_read() {
    // [Datenformate C.5] sequence A: ":28E:", ":13A::STAT//",
    // ":98A::PREP//", ":69A::STAT//" "von Datum / bis Datum".
    let read = read536("mt536/sales.sta");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let statement = &read.value[0];
    let pagination = statement.pagination().unwrap();
    assert_eq!((pagination.page(), pagination.continuation()), (1, Continuation::Only));
    assert_eq!(statement.number(), Some("008"));
    assert_eq!(statement.prepared(), Some(day(2026, 12, 1)));
    assert_eq!(statement.period(), Some((day(2026, 11, 1), day(2026, 11, 30))));
    assert_eq!(statement.securities().len(), 2);
}

#[test]
fn a_sale_is_a_delivery_between_opening_and_closing_balance() {
    // [Datenformate C.5] ":93B::FIOP//", ":93B::FICL//", ":36B::PSTA//",
    // ":19A::PSTA//" without "N" for a credit, ":22H::REDE//DELI",
    // ":98A::ESET//" and ":98A::SETT//".
    let statement = only("mt536/sales.sta");
    let shares = security(&statement, 0);
    assert_eq!(shares.security().isin(), Some("DE000TEST005"));
    assert_eq!(shares.price().unwrap().value(), PriceValue::Amount(money("18.9", "EUR")));
    assert_eq!(shares.balance(BalanceTiming::FirstOpening).unwrap().quantity(), units("150"));
    assert_eq!(shares.balance(BalanceTiming::FinalClosing).unwrap().quantity(), units("120"));
    let [sale] = shares.transactions() else { panic!("one transaction expected") };
    assert_eq!((sale.quantity(), sale.amount()), (units("30"), Some(money("561", "EUR"))));
    assert_eq!((sale.indicator(), sale.direction()), (TransactionIndicator::Settlement, SettlementDirection::Delivery));
    assert_eq!((sale.trade_date(), sale.settlement_date()), (Some(day(2026, 11, 24)), Some(day(2026, 11, 26))));
    assert!(!sale.is_reversal() && sale.narrative().is_empty());
}

#[test]
fn a_bond_sale_by_wkn_has_accrued_days_and_interest() {
    // [Datenformate C.5] `:35B:` "/DE/" with two description lines,
    // ":36B::PSTA//FAMT/", ":99A::DAAC//", ":19A::ACRU//".
    let statement = only("mt536/sales.sta");
    let bond = security(&statement, 1);
    assert_eq!((bond.security().isin(), bond.security().wkn()), (None, Some("TEST09")));
    assert_eq!(bond.security().description_lines(), ["Beispiel Energie Anleihe", "2025 (2030)"]);
    assert_eq!(bond.price().unwrap().value(), PriceValue::Percent(dec("102")));
    assert_eq!(bond.balances().len(), 2);
    let sale = &bond.transactions()[0];
    assert_eq!((sale.quantity(), sale.accrued_days()), (face("4000"), Some(112)));
    assert_eq!((sale.amount(), sale.accrued_interest()), (Some(money("4080", "EUR")), Some(money("43.56", "EUR"))));
}

#[test]
fn a_price_in_option_b_with_percent_is_a_percentage_and_reported() {
    // [Datenformate C.5]: the table gives a percentage as option A
    // (":90A::", "//PRCT/"); the chapter's example writes it in option B.
    let document = variant("mt536/sales.sta", ":90A::MRKT//PRCT/102,", ":90B::MRKT//PRCT/102,");
    let read = read536_bytes(&document).unwrap();
    let bond = security(&read.value[0], 1);
    assert_eq!(bond.price().unwrap().value(), PriceValue::Percent(dec("102")));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":90B:"), "{:?}", read.diagnostics);
    assert_eq!(read.diagnostics.len(), 1, "{:?}", read.diagnostics);
}

#[test]
fn the_examples_general_information_is_read() {
    // [Datenformate C.5] sequence A: ":28E:1/ONLY", ":13A::STAT//005",
    // ":98A::PREP//19990530", ":69A::STAT//19990501/19990529".
    let Some(statement) = example() else { return };
    let pagination = statement.pagination().unwrap();
    assert_eq!((pagination.page(), pagination.continuation()), (1, Continuation::Only));
    assert_eq!(statement.number(), Some("005"));
    assert_eq!(statement.prepared(), Some(day(1999, 5, 30)));
    assert_eq!(statement.period(), Some((day(1999, 5, 1), day(1999, 5, 29))));
    assert_eq!((statement.depot().bank_code(), statement.depot().number()), (Some("10020030"), "1234567"));
    assert!(statement.has_transactions());
    assert_eq!(statement.securities().len(), 3);
}

#[test]
fn the_examples_purchase_is_a_receipt_with_balances_before_and_after() {
    // [Datenformate C.5] "Kauf (Zugang) von 100 Stück Mustermann AG mit
    // Schlusstag 15. Mai 1999": ":93B::FIOP//UNIT/200,", ":93B::FICL//UNIT/300,",
    // ":36B::PSTA//UNIT/100,", ":19A::PSTA//NEUR5270,", ":22H::REDE//RECE".
    let Some(statement) = example() else { return };
    let shares = security(&statement, 0);
    assert_eq!(shares.security().isin(), Some("DE0123456789"));
    assert_eq!(shares.price().unwrap().value(), PriceValue::Amount(money("52.7", "EUR")));
    assert_eq!(shares.balance(BalanceTiming::FirstOpening).unwrap().quantity(), units("200"));
    assert_eq!(shares.balance(BalanceTiming::FinalClosing).unwrap().quantity(), units("300"));
    let [purchase] = shares.transactions() else { panic!("one transaction expected") };
    assert_eq!(purchase.quantity(), units("100"));
    assert_eq!(purchase.amount(), Some(money("-5270", "EUR")));
    assert_eq!(
        (purchase.indicator(), purchase.direction()),
        (TransactionIndicator::Settlement, SettlementDirection::Receipt)
    );
    assert_eq!((purchase.trade_date(), purchase.settlement_date()), (Some(day(1999, 5, 15)), Some(day(1999, 5, 17))));
    assert!(!purchase.is_reversal());
    assert!(purchase.narrative().is_empty());
}

#[test]
fn the_examples_sale_is_a_delivery() {
    // [Datenformate C.5] "Verkauf (Abgang) von 70 Stück Mustermann AG mit
    // Schlusstag 28. Mai 1999": ":22H::REDE//DELI", ":19A::PSTA//EUR4333,".
    let Some(statement) = example() else { return };
    let sale = &security(&statement, 1).transactions()[0];
    assert_eq!((sale.quantity(), sale.direction()), (units("70"), SettlementDirection::Delivery));
    assert_eq!(sale.amount(), Some(money("4333", "EUR")));
    assert_eq!(sale.trade_date(), Some(day(1999, 5, 28)));
}

#[test]
fn the_examples_bond_sale_has_accrued_days_and_interest() {
    // [Datenformate C.5] "Verkauf (Abgang) von 5.000 CAD 6,5 %
    // DaimlerChrysler Lux. Fin.": ":36B::PSTA//FAMT/5000,", ":99A::DAAC//003",
    // ":19A::ACRU//CAD2,71".
    let Some(statement) = example() else { return };
    let bond = security(&statement, 2);
    assert_eq!((bond.security().isin(), bond.security().wkn()), (None, Some("987654")));
    assert_eq!(bond.security().description_lines(), ["DaimlerChrysler Lux. Fin.", "1999 (2002)"]);
    assert_eq!(bond.balances().len(), 1);
    let sale = &bond.transactions()[0];
    assert_eq!((sale.quantity(), sale.accrued_days()), (face("5000"), Some(3)));
    assert_eq!((sale.amount(), sale.accrued_interest()), (Some(money("5250", "CAD")), Some(money("2.71", "CAD"))));
}

#[test]
fn the_examples_price_in_option_b_with_percent_is_a_percentage_and_reported() {
    // [Datenformate C.5]: the table gives a percentage as option A
    // (":90A::", "//PRCT/"), the example writes ":90B::MRKT//PRCT/105,".
    let Some(example) = spec_vector("mt536/spec_example.sta") else { return };
    let read = read536_bytes(&example).unwrap();
    let bond = security(&read.value[0], 2);
    assert_eq!(bond.price().unwrap().value(), PriceValue::Percent(dec("105")));
    assert!(has_at(&read.diagnostics, DiagnosticKind::Structure, ":90B:"), "{:?}", read.diagnostics);
    assert_eq!(read.diagnostics.len(), 1, "{:?}", read.diagnostics);
}

#[test]
fn a_period_in_option_b_has_times() {
    // [Datenformate C.5] ":69B::STAT//" "von Datum, Uhrzeit / bis Datum,
    // Uhrzeit"; ":98C::PREP//" with a time.
    let read = read536("mt536/transactions.sta");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let statement = &read.value[0];
    assert_eq!(statement.period(), Some((at(2026, 11, 1, (0, 0, 0)), at(2026, 11, 30, (23, 59, 59)))));
    assert_eq!(statement.prepared(), Some(at(2026, 12, 4, (8, 0, 0))));
}

#[test]
fn both_spellings_of_field_23g_are_read() {
    // [Datenformate C.5] the table spells "„:23G::NEWM“", the example
    // ":23G:NEWM" (as MT 535 does); both are read without a report.
    let other = variant("mt536/transactions.sta", ":23G::NEWM", ":23G:NEWM");
    let read = read536_bytes(&other).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    assert_eq!(read.value, read536("mt536/transactions.sta").value);
}

#[test]
fn the_narrative_keeps_its_lines_and_the_trade_date_its_time() {
    // [Datenformate C.5] ":70E::TRDE//" "beliebige Informationen zum Umsatz"
    // (up to ten lines, no structure); ":98C::ESET//" with a time.
    let statement = only("mt536/transactions.sta");
    let purchase = &security(&statement, 0).transactions()[0];
    assert_eq!(purchase.narrative(), ["Kauf ueber XETRA", "Ordernummer 4711"]);
    assert_eq!(purchase.trade_date(), Some(at(2026, 11, 10, (9, 15, 12))));
    assert_eq!((purchase.quantity(), purchase.amount()), (units("15.5"), Some(money("-1860", "EUR"))));
    let printed = format!("{purchase:?}");
    assert!(!printed.contains("Ordernummer"), "the narrative is personal: {printed}");
}

#[test]
fn a_reversal_is_marked() {
    // [Datenformate C.5] ":25D::MOVE//REVE": "Feld wird nur gesendet, wenn
    // Bewegung die Umkehrung einer vorherigen Bewegung ist
    // (Stornokennzeichen)".
    let statement = only("mt536/transactions.sta");
    let reversed = &security(&statement, 0).transactions()[1];
    assert!(reversed.is_reversal());
    assert_eq!((reversed.direction(), reversed.quantity()), (SettlementDirection::Delivery, units("2")));
    assert_eq!(reversed.settlement_date(), Some(day(2026, 11, 24)));
}

#[test]
fn intermediate_balances_and_a_corporate_action() {
    // [Datenformate C.5] ":93B:" "INOP = Eröffnungssaldo als Zwischensaldo",
    // "INCL = Abschlusssaldo als Zwischensaldo"; ":22F::TRAN//CORP".
    let statement = only("mt536/transactions.sta");
    let bond = security(&statement, 1);
    let balances: Vec<_> = bond.balances().iter().map(|balance| (balance.timing(), balance.quantity())).collect();
    assert_eq!(
        balances,
        [(BalanceTiming::IntermediateOpening, face("3000")), (BalanceTiming::IntermediateClosing, face("5000"))]
    );
    let action = &bond.transactions()[0];
    assert_eq!(action.indicator(), TransactionIndicator::CorporateAction);
    assert_eq!((action.accrued_days(), action.settlement_date()), (Some(45), None));
    assert_eq!(
        (action.amount(), action.accrued_interest()),
        (Some(money("-2020", "EUR")), Some(money("-10.48", "EUR")))
    );
}

#[test]
fn every_transaction_comes_with_its_security_in_document_order() {
    let statement = only("mt536/transactions.sta");
    let flat: Vec<(Option<&str>, Amount)> = statement
        .transactions()
        .map(|(security, transaction)| (security.isin(), transaction.amount().unwrap()))
        .collect();
    assert_eq!(
        flat,
        [
            (Some("DE000TEST001"), money("-1860", "EUR")),
            (Some("DE000TEST001"), money("250", "EUR")),
            (Some("XS000TEST002"), money("-2020", "EUR")),
        ]
    );
}

#[test]
fn no_transactions_is_an_empty_statement() {
    // [Datenformate C.5] ":17B::ACTI//" "„N“, wenn keine Umsätze
    // stattgefunden haben (dann muss Folge B ausgelassen werden)".
    let read = read536("mt536/empty.sta");
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let statement = &read.value[0];
    assert!(!statement.has_transactions() && statement.securities().is_empty());
    assert_eq!(statement.period(), Some((day(2026, 11, 1), day(2026, 11, 30))));
}
