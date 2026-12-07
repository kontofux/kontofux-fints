//! SWIFT MT942, the interim transaction report: DFÜ agreement, appendix 3,
//! version 3.8, chapter 8.3 (`[DK 8.3.x]`); FinTS delivers the transactions
//! not yet booked in it ([Messages C.2.1.1.1.1] "Nicht gebuchte Umsätze":
//! "Es ist das S.W.I.F.T.-Format MT 942 ... einzustellen").

use kontofux_fints_formats::{DiagnosticKind, EntryStatus, Format, Limits, detect, mt940};

use crate::support::{date, eur, has_at, iban, variant, vector};

fn read(document: &[u8]) -> kontofux_fints_formats::Read<Vec<kontofux_fints_formats::Statement>> {
    mt940::read(document, &Limits::default()).unwrap()
}

#[test]
fn an_interim_report_is_told_from_a_statement() {
    // [DK 8.3.1]: :34F: floor limit and :13D: instead of opening balance.
    assert_eq!(detect(&vector("mt942/interim.sta")), Some(Format::Mt942));
    assert_eq!(detect(&vector("mt940/statement.sta")), Some(Format::Mt940));
}

#[test]
fn an_interim_report_has_pending_entries_and_no_balances() {
    // [DK 8.3.1]: no :60a:, :62a:; its entries are not booked yet.
    let read = read(&vector("mt942/interim.sta"));
    let report = &read.value[0];
    assert_eq!(report.id(), Some("STARTDISPE"));
    assert_eq!(report.sequence(), Some("0"));
    assert!(report.balances().is_empty());
    let amounts: Vec<_> = report.entries().iter().map(|entry| entry.amount()).collect();
    assert_eq!(amounts, [eur(15_534), eur(-2_050)]);
    assert!(report.entries().iter().all(|entry| entry.status() == EntryStatus::Pending));
}

#[test]
fn the_entries_of_an_interim_report_are_read_like_those_of_a_statement() {
    // [DK 8.3.2] :61: and :86: "See usage and control guidelines for MT
    // 940".
    let read = read(&vector("mt942/interim.sta"));
    let debit = &read.value[0].entries()[1];
    assert_eq!(debit.value_date(), Some(date(2026, 11, 18)));
    let details = debit.details().unwrap();
    assert_eq!(details.code().gvc(), Some(105));
    assert_eq!(details.references().mandate_id(), Some("M-0815"));
    assert_eq!(details.remittance().unstructured(), ["Beitrag Dezember 2026"]);
    assert_eq!(details.counterparty().unwrap().iban(), Some(&iban("DE87123456780000000002")));
}

#[test]
fn sums_that_match_the_entries_leave_the_report_clean() {
    // [DK 8.3.2] :90D:/:90C: number and total of debit and credit postings.
    assert!(read(&vector("mt942/interim.sta")).is_clean());
}

#[test]
fn sums_that_do_not_match_the_entries_are_reported() {
    let document = variant("mt942/interim.sta", ":90D:1EUR20,50", ":90D:2EUR41,00");
    let read = read(&document);
    assert_eq!(read.value[0].entries().len(), 2);
    assert!(has_at(&read.diagnostics, DiagnosticKind::Inconsistent, ":90D:"));
}
