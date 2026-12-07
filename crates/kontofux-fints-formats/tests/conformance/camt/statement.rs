//! Statement, account, balances and the entry level: [DK 7.1.5], [DK 7.1.6],
//! [DK 7.2.5].

use kontofux_fints_formats::{BalanceKind, Currency, EntryStatus};

use super::{STATEMENT, entry, only, read_bytes};
use crate::support::{date, eur, iban, variant};

#[test]
fn a_statement_has_its_identification_sequence_and_information() {
    // [DK 7.1.5] Stmt/Id, ElctrncSeqNb, AddtlStmtInf.
    let statement = only(STATEMENT);
    assert_eq!(statement.id(), Some("STMT-2026-11-18"));
    assert_eq!(statement.sequence(), Some("42"));
    assert_eq!(statement.additional_information(), Some("Kontoauszug 42"));
}

#[test]
fn the_account_has_its_iban_bank_owner_and_currency() {
    // [DK 7.1.5.1] Acct/Id/IBAN, Ccy, Ownr/Nm; [DK 7.1.5.2] Svcr/FinInstnId/BICFI.
    let statement = only(STATEMENT);
    let account = statement.account();
    assert_eq!(account.iban(), Some(&iban("DE89370400440532013000")));
    assert_eq!(account.bic().map(|bic| bic.as_str()), Some("COBADEFFXXX"));
    assert_eq!(account.name(), Some("Max Mustermann"));
    assert_eq!(statement.currency(), Some(Currency::EUR));
}

#[test]
fn balances_have_their_kind_date_and_signed_amount() {
    // [DK 7.1.5] Bal/Tp/CdOrPrtry/Cd, the codes used in the DK: OPBD
    // (opening balance), CLBD (closing balance), CLAV (closing available);
    // Amt with CdtDbtInd; Dt/Dt.
    let statement = only(STATEMENT);
    let balances: Vec<_> =
        statement.balances().iter().map(|balance| (balance.kind(), balance.date(), balance.amount())).collect();
    assert_eq!(
        balances,
        [
            (BalanceKind::Opening, Some(date(2026, 11, 17)), eur(123_456)),
            (BalanceKind::Closing, Some(date(2026, 11, 18)), eur(154_190)),
            (BalanceKind::Available, Some(date(2026, 11, 18)), eur(154_190)),
        ]
    );
}

#[test]
fn an_entry_has_its_amount_status_dates_and_references() {
    // [DK 7.1.6] NtryRef, Amt, CdtDbtInd, Sts/Cd BOOK, BookgDt, ValDt,
    // AcctSvcrRef (always on the entry level, [DK 7.5]).
    let statement = only(STATEMENT);
    let credit = entry(&statement, 0);
    assert_eq!(credit.amount(), eur(15_534));
    assert_eq!(credit.status(), EntryStatus::Booked);
    assert_eq!((credit.booking_date(), credit.value_date()), (Some(date(2026, 11, 18)), Some(date(2026, 11, 18))));
    assert_eq!(credit.reference(), Some("NTRY-0001"));
    assert_eq!(credit.bank_reference(), Some("BANKREF-0001"));
    assert!(!credit.is_reversal());
    assert_eq!(entry(&statement, 1).amount(), eur(-2_050));
}

#[test]
fn a_reversal_keeps_the_sign_of_its_booking() {
    // [DK 7.1.6] RvslInd: "Even if RvslInd=true CdtDbtInd=DBIT is a debit
    // entry and CdtDbtInd=CRDT is a credit entry."
    let statement = only(STATEMENT);
    let returned = entry(&statement, 2);
    assert!(returned.is_reversal());
    assert_eq!(returned.amount(), eur(2_050));
}

#[test]
fn the_entry_code_has_the_iso_code_and_the_booking_text() {
    // [DK 7.1.8.5.1] BkTxCd/Domn on the entry level; [DK 7.1.6]
    // AddtlNtryInf: "A business transaction code long text".
    let statement = only(STATEMENT);
    let code = entry(&statement, 0).code();
    assert_eq!(code.iso(), Some(("PMNT", "RCDT", "ESCT")));
    assert_eq!(code.booking_text(), Some("SEPA-GUTSCHRIFT"));
    assert_eq!(entry(&statement, 2).code().iso(), Some(("PMNT", "IDDT", "UPDD")));
}

#[test]
fn the_balances_of_the_statement_add_up_with_its_entries() {
    // [Messages D "Gebuchte camt-Umsätze"]: opening and closing balance
    // define one booking day; every entry of it is in the statement.
    let statement = only(STATEMENT);
    let opening = statement.balance(BalanceKind::Opening).unwrap().amount().value.to_minor_units(2).unwrap();
    let total: i64 = statement.entries().iter().map(|entry| entry.amount().value.to_minor_units(2).unwrap()).sum();
    let closing = statement.balance(BalanceKind::Closing).unwrap().amount().value.to_minor_units(2).unwrap();
    assert_eq!(opening + total, closing);
}

#[test]
fn a_debit_balance_is_negative() {
    // [DK 7.1.5] Bal/CdtDbtInd: "Soll (DBIT) bzw. Haben (CRDT)".
    let document = variant(
        STATEMENT,
        "<Amt Ccy=\"EUR\">1234.56</Amt>\n        <CdtDbtInd>CRDT</CdtDbtInd>",
        "<Amt Ccy=\"EUR\">1234.56</Amt>\n        <CdtDbtInd>DBIT</CdtDbtInd>",
    );
    let statement = read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(statement.balance(BalanceKind::Opening).unwrap().amount(), eur(-123_456));
}

#[test]
fn balance_type_codes_have_their_kind() {
    // [DK 7.1.5] "Values used in the DK from ExternalBalanceType1Code":
    // CLAV, CLBD, FWAV, OPBD; "in forwarded camt messages other codes ...
    // may also occur": PRCD (the opening balance of version 02), ITBD and
    // XPCD of the ISO code list.
    for (code, kind) in [
        ("CLAV", BalanceKind::Available),
        ("CLBD", BalanceKind::Closing),
        ("FWAV", BalanceKind::ForwardAvailable),
        ("OPBD", BalanceKind::Opening),
        ("PRCD", BalanceKind::Opening),
        ("ITBD", BalanceKind::Interim),
        ("XPCD", BalanceKind::Expected),
    ] {
        let document = variant(STATEMENT, "<Cd>CLAV</Cd>", &format!("<Cd>{code}</Cd>"));
        let statement = read_bytes(&document).unwrap().value.remove(0);
        assert_eq!(statement.balances()[2].kind(), kind, "{code}");
    }
}

#[test]
fn a_date_given_with_its_time_is_the_day_as_written() {
    // [DK 7.1.6] BookgDt, ValDt: DateAndDateTime2Choice, Dt or DtTm. The
    // day is the one the bank wrote, not the day of the instant in UTC.
    let document = variant(
        STATEMENT,
        "<BookgDt>\n          <Dt>2026-11-18</Dt>\n        </BookgDt>",
        "<BookgDt>\n          <DtTm>2026-11-18T00:30:00+01:00</DtTm>\n        </BookgDt>",
    );
    let statement = read_bytes(&document).unwrap().value.remove(0);
    assert!(statement.entries().iter().all(|entry| entry.booking_date() == Some(date(2026, 11, 18))));
}
