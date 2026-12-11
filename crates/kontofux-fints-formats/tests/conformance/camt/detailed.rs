//! What few banks fill: the statement level beyond its entries ([DK
//! 7.1.5]), the amounts behind an amount ([DK 7.1.7.2], [DK 7.1.7.3], [DK
//! 7.1.8.3]), references ([DK 7.1.7.1]), addresses and banks ([DK 7.1.8.1],
//! [DK 7.1.8.7]), structured remittance information ([DK 7.1.7.6]), dates
//! ([DK 7.1.7.7]), returns ([DK 7.1.7.12]) and cards ([DK 7.1.7.14]).

use kontofux_fints_formats::{
    AmountKind, ChargeBearer, Currency, DateTime, Decimal, DiagnosticKind, DocumentAmountKind, Statement, Totals,
    TransactionDetails,
};

use super::{entry, only, read, read_bytes, single};
use crate::support::{date, eur, has_at, iban, variant};

/// camt.053.001.08.
const DETAILED: &str = "camt/camt053_v08_detailed.xml";
/// camt.052.001.02, which writes some of it differently.
const DETAILED_V02: &str = "camt/camt052_v02_detailed.xml";

fn decimal(text: &str) -> Decimal {
    Decimal::parse(text).unwrap()
}

fn local(at: Option<DateTime>) -> Option<(String, Option<i16>)> {
    at.map(|at| (at.local().to_string(), at.utc_offset_minutes()))
}

fn transaction(statement: &Statement, index: usize) -> &TransactionDetails {
    single(entry(statement, index))
}

#[test]
fn the_vectors_are_read_without_diagnostics() {
    for path in [DETAILED, DETAILED_V02] {
        let read = read(path);
        assert!(read.is_clean(), "{path}: {:?}", read.diagnostics);
    }
}

#[test]
fn a_statement_says_when_it_was_created_and_what_it_covers() {
    let statement = only(DETAILED);
    assert_eq!(local(statement.created_at()), Some(("2026-11-19T22:15:00".to_owned(), Some(60))));
    let period = statement.period().unwrap();
    assert_eq!(period.from().local().to_string(), "2026-11-19T00:00:00");
    assert_eq!(period.to().local().to_string(), "2026-11-19T23:59:59");
}

#[test]
fn without_a_time_of_its_own_a_statement_has_that_of_the_message() {
    // CreDtTm is optional in a statement of version 08, not in GrpHdr.
    let document = variant(DETAILED, "<CreDtTm>2026-11-19T22:15:00.250+01:00</CreDtTm>", "");
    let statement = read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(local(statement.created_at()), Some(("2026-11-19T21:15:00".to_owned(), Some(0))));
}

#[test]
fn a_date_that_is_not_one_is_reported_and_absent() {
    for (value, field) in [
        ("2026-11-19T22:15:00.250+01:00", "Stmt/CreDtTm"),
        ("2026-11-19T23:59:59+01:00", "Stmt/FrToDt"),
        ("2026-11-19T21:15:00Z", "GrpHdr/CreDtTm"),
        ("2026-11-18T14:03:08Z", "RltdDts/AccptncDtTm"),
    ] {
        let read = read_bytes(&variant(DETAILED, value, "gestern")).unwrap();
        assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidDate, field), "{field}: {:?}", read.diagnostics);
    }
}

#[test]
fn the_totals_of_the_entries_are_the_bank_s() {
    let statement = only(DETAILED);
    let summary = statement.summary().unwrap();
    let of = |totals: Option<Totals>| totals.map(|totals| (totals.count(), totals.sum()));
    assert_eq!(of(summary.all()), Some((Some(4), Some(decimal("539.92")))));
    assert_eq!(of(summary.credits()), Some((Some(1), Some(decimal("300.00")))));
    assert_eq!(of(summary.debits()), Some((Some(3), Some(decimal("239.92")))));
    assert_eq!(summary.net(), Some(decimal("60.08")));
    // Version 02: TtlNetNtryAmt and CdtDbtInd beside the number.
    let report = only(DETAILED_V02);
    let summary = report.summary().unwrap();
    assert_eq!((summary.net(), summary.credits()), (Some(decimal("-52.40")), None));
}

#[test]
fn the_interest_conditions_of_the_account_are_rates_with_their_range() {
    let statement = only(DETAILED);
    let [overdraft] = statement.interest() else { panic!("{:?}", statement.interest()) };
    assert_eq!((overdraft.kind(), overdraft.amount()), (Some("Dispositionskredit"), None));
    let [rate, words] = overdraft.rates() else { panic!("{overdraft:?}") };
    assert_eq!((rate.percent(), rate.is_credit()), (Some(decimal("9.75")), Some(false)));
    let euros = |amount: Option<kontofux_fints_formats::Amount>| amount.and_then(|a| a.value.to_minor_units(0));
    assert_eq!((euros(rate.from()), euros(rate.to())), (Some(0), Some(2_000)));
    assert_eq!((words.percent(), words.text()), (None, Some("auf Anfrage")));
}

#[test]
fn a_balance_has_its_credit_line_and_time() {
    let statement = only(DETAILED);
    let closing = &statement.balances()[1];
    assert_eq!(local(closing.date_time()), Some(("2026-11-19T22:00:00".to_owned(), Some(60))));
    assert_eq!(closing.date(), Some(date(2026, 11, 19)));
    let [line] = closing.credit_lines() else { panic!("{closing:?}") };
    assert_eq!((line.is_included(), line.amount()), (false, Some(eur(200_000))));
    assert_eq!((line.kind(), line.date()), (Some("Dispositionskredit"), Some(date(2026, 11, 19))));
    assert!(statement.balances()[0].credit_lines().is_empty());
    let line = &only(DETAILED_V02).balances()[0].credit_lines()[0].clone();
    assert_eq!((line.is_included(), line.amount(), line.kind()), (true, Some(eur(50_000)), None));
}

#[test]
fn the_account_has_the_address_of_its_holder_and_its_bank() {
    let statement = only(DETAILED);
    let account = statement.account();
    let address = account.address().unwrap();
    assert_eq!((address.street(), address.building_number()), (Some("Musterweg"), Some("1")));
    assert_eq!((address.post_code(), address.town()), (Some("12345"), Some("Musterstadt")));
    assert_eq!((account.bank_name(), account.bank_code()), (Some("Musterbank"), Some("37040044")));
}

#[test]
fn a_payment_in_another_currency_has_its_rate_and_every_amount() {
    let statement = only(DETAILED);
    let payment = transaction(&statement, 0);
    let dollar = Currency::new("USD").unwrap();
    let [rate] = payment.exchange_rates() else { panic!("{payment:?}") };
    assert_eq!((rate.amount_kind(), rate.rate()), (AmountKind::Instructed, decimal("1.0850")));
    assert_eq!((rate.source_currency(), rate.target_currency()), (dollar, Some(Currency::EUR)));
    assert_eq!((rate.unit_currency(), rate.contract_id()), (Some(Currency::EUR), Some("FX-0001")));
    assert_eq!(local(rate.quoted_at()), Some(("2026-11-18T14:00:00".to_owned(), Some(0))));
    assert_eq!((payment.counter_value(), payment.announced_amount()), (Some(eur(9_217)), Some(eur(9_250))));
    let [tip] = payment.proprietary_amounts() else { panic!("{payment:?}") };
    assert_eq!((tip.name(), tip.amount().currency), ("Trinkgeld", dollar));
}

#[test]
fn a_rate_without_its_currency_or_number_is_reported() {
    for (from, to) in [("<SrcCcy>USD</SrcCcy>", "<SrcCcy>?</SrcCcy>"), ("1.0850", "-1")] {
        let read = read_bytes(&variant(DETAILED, from, to)).unwrap();
        assert!(transaction(&read.value[0], 0).exchange_rates().is_empty());
        assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAmount, "InstdAmt/CcyXchg"));
    }
}

#[test]
fn an_amount_or_a_rate_that_is_not_one_is_reported_and_absent() {
    for (from, to, field) in [
        ("<Amt Ccy=\"EUR\">92.17</Amt>", "<Amt Ccy=\"EUR\">viel</Amt>", "TxDtls/AmtDtls/CntrValAmt/Amt"),
        ("<TrgtCcy>EUR</TrgtCcy>", "<TrgtCcy>?</TrgtCcy>", "AmtDtls/InstdAmt/TrgtCcy"),
        (">1.75</TtlChrgsAndTaxAmt>", ">viel</TtlChrgsAndTaxAmt>", "TxDtls/Chrgs/TtlChrgsAndTaxAmt"),
        ("<Rate>1.5</Rate>", "<Rate>viel</Rate>", "TxDtls/Chrgs/Rate"),
        ("<Rate>19</Rate>", "<Rate>viel</Rate>", "TxDtls/Chrgs/Tax/Rate"),
        (">0.24</Amt>", ">viel</Amt>", "TxDtls/Chrgs/Tax/Amt"),
        (">0.60</TtlIntrstAndTaxAmt>", ">viel</TtlIntrstAndTaxAmt>", "TxDtls/Intrst/TtlIntrstAndTaxAmt"),
        ("<Pctg>9.75</Pctg>", "<Pctg>viel</Pctg>", "Stmt/Intrst/Rate/Tp/Pctg"),
        ("<BdryAmt>2000</BdryAmt>", "<BdryAmt>viel</BdryAmt>", "Stmt/Intrst/Rate/VldtyRg"),
        ("<Sum>539.92</Sum>", "<Sum>viel</Sum>", "Stmt/TxsSummry/TtlNtries/Sum"),
        ("<Amt>60.08</Amt>", "<Amt>viel</Amt>", "Stmt/TxsSummry/TtlNtries/TtlNetNtry"),
    ] {
        let read = read_bytes(&variant(DETAILED, from, to)).unwrap();
        let reported = read.diagnostics.iter().filter(|found| found.location.field.ends_with(field)).count();
        assert_eq!((reported, read.diagnostics.len()), (1, 1), "{field}: {:?}", read.diagnostics);
    }
    // A total that cannot be read is not made up from the records.
    let document = variant(DETAILED, ">1.75</TtlChrgsAndTaxAmt>", ">viel</TtlChrgsAndTaxAmt>");
    assert_eq!(transaction(&read_bytes(&document).unwrap().value[0], 0).charges(), None);
}

#[test]
fn elements_that_say_nothing_are_no_records() {
    for empty in ["<Intrst/>", "<Intrst><Rate/></Intrst>", "<Intrst><Rate><Tp/></Rate><Tax/></Intrst>"] {
        let document = variant(super::STATEMENT, "<Bal>", &format!("{}<Bal><CdtLine/>", empty.repeat(3)));
        let statement = read_bytes(&document).unwrap().value.remove(0);
        assert!(statement.interest().is_empty(), "{empty}");
        assert!(statement.balances()[0].credit_lines().is_empty());
    }
    let document = variant(
        super::STATEMENT,
        "<NtryRef>NTRY-0001</NtryRef>",
        "<NtryRef>NTRY-0001</NtryRef><AmtDtls/><Intrst><Rcrd/><Rcrd/></Intrst>",
    );
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let entry = entry(&statement, 0);
    assert!(entry.amount_details().is_none() && entry.interest().is_empty());
}

#[test]
fn charges_are_listed_one_by_one() {
    let statement = only(DETAILED);
    let payment = transaction(&statement, 0);
    assert_eq!(payment.charges(), Some(eur(175)));
    let [fee, abroad] = payment.charge_records() else { panic!("{payment:?}") };
    assert_eq!((fee.amount(), fee.is_credit(), fee.is_included()), (eur(150), Some(false), Some(true)));
    assert_eq!((fee.code(), fee.name(), fee.rate()), (Some("COMM"), None, Some(decimal("1.5"))));
    assert_eq!((fee.bearer(), fee.agent()), (Some(ChargeBearer::Debtor), Some("Musterbank")));
    let tax = fee.tax().unwrap();
    assert_eq!((tax.kind(), tax.rate(), tax.amount()), (Some("VAT"), Some(decimal("19")), Some(eur(24))));
    assert_eq!((abroad.name(), abroad.is_included()), (Some("Auslandsentgelt"), Some(false)));
    assert_eq!((abroad.bearer(), abroad.is_credit()), (Some(ChargeBearer::Shared), None));
}

#[test]
fn each_charges_element_of_version_02_is_a_record() {
    // ChargesInformation6: Chrgs [0..n] with Amt, not Rcrd.
    let report = only(DETAILED_V02);
    let payment = transaction(&report, 0);
    assert_eq!(payment.charges(), Some(eur(200)));
    let [fee, express] = payment.charge_records() else { panic!("{payment:?}") };
    assert_eq!((fee.amount(), fee.code(), fee.agent()), (eur(150), Some("COMM"), Some("COBADEFFXXX")));
    assert_eq!((fee.bearer(), express.name()), (Some(ChargeBearer::ServiceLevel), Some("Eilzuschlag")));
}

#[test]
fn charges_that_do_not_add_up_have_no_total() {
    let total = "<TtlChrgsAndTaxAmt Ccy=\"EUR\">1.75</TtlChrgsAndTaxAmt>";
    let document = variant(DETAILED, total, "");
    assert_eq!(transaction(&read_bytes(&document).unwrap().value[0], 0).charges(), Some(eur(175)));
    // One charged and one paid back; one in another currency; one unreadable.
    for (from, to) in [
        ("<CdtDbtInd>DBIT</CdtDbtInd>\n                <ChrgInclInd>", "<CdtDbtInd>CRDT</CdtDbtInd><ChrgInclInd>"),
        ("<Amt Ccy=\"EUR\">0.25</Amt>", "<Amt Ccy=\"USD\">0.25</Amt>"),
        ("<Amt Ccy=\"EUR\">0.25</Amt>", "<Amt Ccy=\"EUR\">viel</Amt>"),
    ] {
        let document = crate::support::replaced(&document, from, to);
        let read = read_bytes(&document).unwrap();
        let payment = transaction(&read.value[0], 0);
        assert_eq!(payment.charges(), None, "{to}");
        assert!(!payment.charge_records().is_empty());
    }
}

#[test]
fn an_unknown_charge_bearer_is_reported() {
    let read = read_bytes(&variant(DETAILED, "<Br>SHAR</Br>", "<Br>XXXX</Br>")).unwrap();
    assert_eq!(transaction(&read.value[0], 0).charge_records()[1].bearer(), Some(ChargeBearer::Other));
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownCode, "TxDtls/Chrgs/Br"));
}

#[test]
fn every_reference_is_read() {
    let statement = only(DETAILED);
    let references = transaction(&statement, 0).references();
    assert_eq!((references.message_id(), references.transaction_id()), (Some("MSG-CARD-1"), Some("TXID-0001")));
    assert_eq!(references.uetr(), Some("eb6305c9-1f7f-49de-aed0-16487c27b42d"));
    assert_eq!(references.clearing_system(), Some("CLEARING-0001"));
    let others: Vec<_> = references.others().iter().map(|other| (other.name(), other.value())).collect();
    assert_eq!(others, [("Belegnummer", "4711"), ("Trace", "0815"), ("AcctSvcrTxId", "SVCR-0001")]);
    let report = only(DETAILED_V02);
    let references = transaction(&report, 0).references();
    assert_eq!((references.message_id(), references.transaction_id()), (None, Some("TXID-0002")));
    assert_eq!((references.cheque_number(), references.others().len()), (Some("0000654321"), 1));
    assert_eq!(references.originator_id(), Some("ORIGINATOR-1"));
}

#[test]
fn a_cheque_number_may_stand_in_the_end_to_end_identification() {
    // [DK 7.1.7.1] EndToEndId: "Constant "SCHECK NR. " followed by the
    // cheque number."
    let statement = only(DETAILED);
    let references = transaction(&statement, 1).references();
    assert_eq!(references.cheque_number(), Some("0000123456"));
    assert_eq!(references.end_to_end_id(), Some("SCHECK NR. 0000123456"));
}

#[test]
fn an_address_is_structured_or_lines() {
    let statement = only(DETAILED);
    let creditor = transaction(&statement, 0).counterparty().unwrap();
    let address = creditor.address().unwrap();
    assert_eq!((address.street(), address.building_number()), (Some("Main Street"), Some("12")));
    assert_eq!((address.post_box(), address.post_code()), (Some("99"), Some("10001")));
    assert_eq!((address.town(), address.subdivision(), address.country()), (Some("New York"), Some("NY"), Some("US")));
    assert_eq!(address.lines(), ["Accounting", "Corner 5th Avenue"]);
    let report = only(DETAILED_V02);
    let creditor = transaction(&report, 0).counterparty().unwrap();
    assert_eq!(creditor.address().unwrap().lines(), ["Musterweg 1", "12345 Musterstadt"]);
}

#[test]
fn a_bank_without_a_bic_has_its_number_name_and_address() {
    let statement = only(DETAILED);
    let creditor = transaction(&statement, 0).counterparty().unwrap();
    assert_eq!((creditor.account_number(), creditor.bank_code()), (Some("000123456789"), Some("999999992")));
    assert_eq!(creditor.bank_name(), Some("Muster Bank of New York"));
    assert_eq!(creditor.bank_address().and_then(|address| address.country()), Some("US"));
}

#[test]
fn the_dates_of_the_payment_are_read() {
    let statement = only(DETAILED);
    let dates = transaction(&statement, 0).dates().unwrap();
    assert_eq!(local(dates.transaction()), Some(("2026-11-18T09:03:07".to_owned(), Some(-300))));
    assert_eq!(dates.transaction().unwrap().to_utc().unwrap().to_string(), "2026-11-18T14:03:07");
    assert_eq!(local(dates.accepted()), Some(("2026-11-18T14:03:08".to_owned(), Some(0))));
    assert_eq!(dates.interbank_settlement(), Some(date(2026, 11, 19)));
    assert_eq!((dates.trade(), dates.contractual_settlement(), dates.start(), dates.end()), (None, None, None, None));
    // A time without an offset has none.
    let report = only(DETAILED_V02);
    let dates = transaction(&report, 0).dates().unwrap();
    assert_eq!(local(dates.transaction()), Some(("2026-11-19T09:59:00".to_owned(), None)));
    assert!(transaction(&statement, 1).dates().is_none());
}

#[test]
fn a_card_has_a_masked_number_and_nothing_that_authorises() {
    let statement = only(DETAILED);
    let card = transaction(&statement, 0).card().unwrap();
    assert_eq!((card.masked_number(), card.sequence_number()), (Some("************1111"), Some("01")));
    assert_eq!((card.brand(), card.terminal_id()), (Some("MUSTERCARD"), Some("TERM-0001")));
    assert_eq!((card.terminal_name(), card.reference()), (Some("Muster Coffee 5th Ave"), Some("POS-0001")));
    assert_eq!(local(card.paid_at()), Some(("2026-11-18T09:03:07".to_owned(), Some(-300))));
}

#[test]
fn words_and_rules_of_a_transaction_are_read() {
    let statement = only(DETAILED);
    assert_eq!(transaction(&statement, 0).additional_information(), Some("Kartenzahlung Ausland"));
    let transfer = transaction(&statement, 1);
    assert_eq!((transfer.local_instrument(), transfer.additional_information()), (Some("INST"), None));
    assert_eq!(transfer.remittance().purpose_text(), Some("Rechnungen"));
    assert_eq!(transfer.remittance().purpose_code(), None);
}

#[test]
fn structured_remittance_information_names_the_invoices() {
    let statement = only(DETAILED);
    let remittance = transaction(&statement, 1).remittance();
    assert_eq!(remittance.creditor_reference(), Some("RF18539007547034"));
    let [first, second] = remittance.structured() else { panic!("{remittance:?}") };
    assert_eq!((first.reference(), first.reference_type()), (Some("RF18539007547034"), Some("SCOR")));
    assert_eq!(second.reference(), Some("ZWEITE-REFERENZ"));
    let documents: Vec<_> = first.documents().iter().map(|d| (d.kind(), d.number(), d.date())).collect();
    assert_eq!(
        documents,
        [(Some("CINV"), Some("RE-2026-0042"), Some(date(2026, 11, 10))), (None, Some("RE-2026-0043"), None)]
    );
    let amounts: Vec<_> = first.amounts().iter().map(|a| (a.kind(), a.amount(), a.reason())).collect();
    assert_eq!(
        amounts,
        [
            (DocumentAmountKind::Due, eur(32_000), None),
            (DocumentAmountKind::Discount, eur(640), Some("Skonto")),
            (DocumentAmountKind::Adjustment, eur(1_360), Some("Ware beschaedigt")),
            (DocumentAmountKind::Remitted, eur(30_000), None),
        ]
    );
    assert_eq!(first.amounts()[2].is_credit(), Some(true));
    assert_eq!((first.invoicer(), first.invoicee()), (Some("Muster Handel"), Some("Muster Einkauf")));
    assert_eq!(first.additional_information(), ["Danke"]);
}

#[test]
fn discount_and_tax_of_version_02_are_plain_amounts() {
    let report = only(DETAILED_V02);
    let block = &transaction(&report, 0).remittance().structured()[0];
    let amounts: Vec<_> = block.amounts().iter().map(|a| (a.kind(), a.amount())).collect();
    assert_eq!(amounts, [(DocumentAmountKind::Discount, eur(100)), (DocumentAmountKind::Tax, eur(798))]);
}

#[test]
fn a_return_has_the_bank_s_words_and_the_code_of_the_original() {
    // [DK 7.1.7.12] AddtlInf: REJECT or RETURN/REFUND, and the cause.
    let statement = only(DETAILED);
    let returned = transaction(&statement, 2);
    assert_eq!(returned.return_reason(), Some("AC04"));
    let details = returned.return_details().unwrap();
    assert_eq!(details.information(), ["REJECT Account closed", "Konto aufgeloest"]);
    assert_eq!(details.original_code().and_then(|code| code.gvc()), Some(171));
    assert_eq!(details.originator(), Some("Musterbank Nord"));
}

#[test]
fn interest_within_an_amount_has_its_sign_period_and_reason() {
    // [DK 7.1.7.3] the example of an interest compensation.
    let statement = only(DETAILED);
    let returned = transaction(&statement, 2);
    assert_eq!(returned.interest_total(), Some(eur(60)));
    let [interest] = returned.interest() else { panic!("{returned:?}") };
    assert_eq!((interest.amount(), interest.reason()), (Some(eur(-60)), Some("CompstnAmt")));
    assert_eq!(interest.period().map(|period| period.from().date()), Some(date(2026, 11, 1)));
    let report = only(DETAILED_V02);
    let [interest] = transaction(&report, 0).interest() else { panic!() };
    assert_eq!((interest.amount(), interest.kind()), (Some(eur(-40)), Some("OVRN")));
}

#[test]
fn an_entry_has_charges_and_amounts_of_its_own() {
    // [DK 7.1.6] Chrgs "which are assigned directly to a batched
    // transaction file"; AddtlInfInd: "Any reference to a camt.054 message".
    let statement = only(DETAILED);
    let batch = entry(&statement, 3);
    assert_eq!((batch.charges(), batch.charge_records().len()), (Some(eur(190)), 1));
    assert_eq!(batch.amount_details().and_then(|amounts| amounts.instructed()), Some(eur(12_000)));
    assert_eq!(batch.details_message_id(), Some("CAMT054-0001"));
    let card = entry(&statement, 0);
    assert_eq!(local(card.booked_at()), Some(("2026-11-19T06:30:00".to_owned(), Some(60))));
    assert_eq!(card.booking_date(), Some(date(2026, 11, 19)));
    assert!(card.amount_details().is_none() && batch.booked_at().is_none());
}

#[test]
fn an_iso_code_with_a_part_missing_gives_what_is_there() {
    let document = variant(DETAILED, "<SubFmlyCd>POSD</SubFmlyCd>", "");
    let read = read_bytes(&document).unwrap();
    let code = transaction(&read.value[0], 0).code();
    assert_eq!(code.iso(), None);
    assert_eq!((code.domain(), code.family(), code.sub_family()), (Some("PMNT"), Some("CCRD"), None));
}

#[test]
fn an_unreadable_entry_keeps_its_text_without_the_card() {
    let document =
        variant(DETAILED, "<Amt Ccy=\"EUR\">93.92</Amt>\n        <CdtDbtInd>DBIT", "<Amt>x</Amt><CdtDbtInd>DBIT");
    let read = read_bytes(&document).unwrap();
    let [unreadable] = read.value[0].unreadable() else { panic!("{:?}", read.value[0].unreadable()) };
    let content = unreadable.content().unwrap();
    assert!(content.starts_with("<Ntry><NtryRef>NTRY-0001</NtryRef><Amt>x</Amt>"), "{content}");
    assert!(content.contains("Muster Coffee Inc.") && content.contains("<PAN>************1111</PAN>"));
    assert!(!content.contains("4111111111111111") && !content.contains("2029-12"));
    // Wherever the bank puts them, and the account of a prepaid card.
    let more = "<CardTx><PrePdAcct><Id><Othr><Id>0815</Id></Othr></Id></PrePdAcct></CardTx><SplmtryData><Envlp>\
                <CardData><PAN>4111111111111111</PAN><XpryDt>2030-01</XpryDt></CardData></Envlp></SplmtryData></TxDtls>";
    let document = crate::support::replaced(&document, "</TxDtls>", more);
    let read = read_bytes(&document).unwrap();
    let content = read.value[0].unreadable()[0].content().unwrap();
    assert!(content.contains("<PrePdAcct></PrePdAcct>") && content.contains("<SplmtryData></SplmtryData>"));
    assert!(["0815</Id></Othr></Id></PrePd", "4111111111111111", "2030-01"].iter().all(|data| !content.contains(data)));
}

#[test]
fn nothing_personal_of_the_details_is_printed() {
    let statement = only(DETAILED);
    let debug = format!("{statement:?}");
    for personal in [
        "Muster",
        "Main Street",
        "1111",
        "TERM-",
        "POS-",
        "RE-2026",
        "RF18",
        "Danke",
        "Skonto",
        "TXID",
        "eb6305c9",
        "4711",
        "Belegnummer",
        "FX-0001",
        "Account closed",
        "Kartenzahlung",
        "Trinkgeld",
        "Auslandsentgelt",
        "Rechnungen",
    ] {
        assert!(!debug.contains(personal), "{personal} in {debug}");
    }
}

#[test]
fn a_transaction_without_any_of_it_says_so() {
    let statement = only(super::STATEMENT);
    let plain = single(entry(&statement, 0));
    assert!(plain.exchange_rates().is_empty() && plain.charge_records().is_empty() && plain.interest().is_empty());
    assert!(plain.card().is_none() && plain.dates().is_none() && plain.return_details().is_none());
    assert!(plain.other_fields().is_empty() && plain.references().others().is_empty());
    assert!(statement.period().is_none() && statement.summary().is_none() && statement.interest().is_empty());
}

#[test]
fn a_bank_as_a_party_is_named() {
    // [DK 7.1.8.6] Party40Choice: "Representation of the party (if the
    // party is a financial institution)", Agt instead of Pty.
    let statement = only(DETAILED);
    let debtor = transaction(&statement, 1).counterparty().unwrap();
    assert_eq!(debtor.name(), Some("Musterbank Nord"));
    assert_eq!(debtor.iban(), Some(&iban("DE17123456780000000001")));
}
