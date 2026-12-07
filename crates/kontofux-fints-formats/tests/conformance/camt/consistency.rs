//! What the amounts, counts and parties of an entry say about each other:
//! the amount booked is the entry's ([DK 3.9 7.1.7], [DK 3.9 7.1.7.2]),
//! the transactions of a batch add up to it ([DK 7.1.7] sum rule, [DK
//! 7.4]), and the counterparty of an R-transaction is the other side of
//! the original payment ([DK 7.1.7.4], [DK 3.8 8.2.4] footnote 53).

use kontofux_fints_formats::{Amount, DiagnosticKind, EntryStatus, Statement, Transaction};

use super::{entry, read_bytes, single};
use crate::support::{eur, has_at, iban};

/// The IBAN of the statements' own account.
const OWN: &str = "DE89370400440532013000";

/// A camt document of `schema` with one statement or report of the own
/// account and `entries`.
fn document(schema: &str, entries: &str) -> Vec<u8> {
    let (message, statement) =
        if schema.starts_with("camt.053") { ("BkToCstmrStmt", "Stmt") } else { ("BkToCstmrAcctRpt", "Rpt") };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:{schema}"><{message}><GrpHdr><MsgId>M</MsgId></GrpHdr>
<{statement}><Id>S</Id><Acct><Id><IBAN>{OWN}</IBAN></Id></Acct>
{entries}
</{statement}></{message}></Document>"#
    )
    .into_bytes()
}

fn statement(schema: &str, entries: &str) -> (Statement, Vec<kontofux_fints_formats::Diagnostic>) {
    let mut read = read_bytes(&document(schema, entries)).unwrap();
    (read.value.remove(0), read.diagnostics)
}

fn money(text: &str, currency: &str) -> Amount {
    Amount {
        value: kontofux_fints_formats::Decimal::parse(text).unwrap(),
        currency: kontofux_fints_formats::Currency::new(currency).unwrap(),
    }
}

/// A version-02 entry of `booked` EUR with one transaction whose `TxAmt` is
/// `settled`.
fn single_v02(booked: &str, indicator: &str, settled: &str) -> String {
    format!(
        "<Ntry><Amt Ccy=\"EUR\">{booked}</Amt><CdtDbtInd>{indicator}</CdtDbtInd><Sts>BOOK</Sts>\
         <NtryDtls><TxDtls><AmtDtls><TxAmt><Amt Ccy=\"{}\">{}</Amt></TxAmt></AmtDtls></TxDtls></NtryDtls></Ntry>",
        &settled[..3],
        &settled[3..]
    )
}

#[test]
fn a_foreign_currency_payment_shows_the_amount_booked() {
    // EUR 92.31 booked for USD 100.00 settled.
    let (statement, diagnostics) = statement("camt.052.001.02", &single_v02("92.31", "DBIT", "USD100.00"));
    let flat: Vec<Transaction<'_>> = statement.transactions().collect();
    assert_eq!(flat[0].amount(), Some(eur(-9_231)));
    let details = single(entry(&statement, 0));
    assert_eq!((details.amount(), details.settlement_amount()), (None, Some(money("100.00", "USD"))));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn a_fee_deducted_by_the_bank_is_not_hidden_by_the_settlement_amount() {
    // EUR 97.50 booked of EUR 100.00 settled.
    let (statement, _) = statement("camt.053.001.02", &single_v02("97.50", "CRDT", "EUR100.00"));
    assert_eq!(statement.transactions().next().and_then(|item| item.amount()), Some(eur(9_750)));
    assert_eq!(single(entry(&statement, 0)).settlement_amount(), Some(eur(10_000)));
}

/// A version-08 batch of `booked` EUR (debit) with the transactions
/// `amounts` and the stated number `count`.
fn batch(booked: &str, count: u32, amounts: &[&str]) -> String {
    let transactions: String = amounts
        .iter()
        .map(|amount| format!("<TxDtls><Amt Ccy=\"EUR\">{amount}</Amt><CdtDbtInd>DBIT</CdtDbtInd></TxDtls>"))
        .collect();
    format!(
        "<Ntry><Amt Ccy=\"EUR\">{booked}</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>\
         <NtryDtls><Btch><NbOfTxs>{count}</NbOfTxs></Btch>{transactions}</NtryDtls></Ntry>"
    )
}

#[test]
fn a_batch_whose_transactions_add_up_is_consistent() {
    let (statement, diagnostics) = statement("camt.053.001.08", &batch("300.00", 2, &["120.00", "180.00"]));
    let amounts: Vec<_> = statement.transactions().map(|item| item.amount()).collect();
    assert_eq!(amounts, [Some(eur(-12_000)), Some(eur(-18_000))]);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn a_batch_whose_transactions_do_not_add_up_is_reported() {
    // [DK 7.1.7] "<Amt> = sum of all <NtryDtls><TxDtls><Amt>".
    let (statement, diagnostics) = statement("camt.053.001.08", &batch("300.00", 2, &["120.00", "170.00"]));
    assert_eq!(statement.entries()[0].amount(), eur(-30_000), "every value stays as sent");
    assert!(has_at(&diagnostics, DiagnosticKind::Inconsistent, "Ntry/NtryDtls/TxDtls/Amt"));
}

#[test]
fn a_batch_with_another_number_of_transactions_than_it_states_is_reported() {
    // Btch/NbOfTxs ([DK 7.4]).
    let (_, diagnostics) = statement("camt.053.001.08", &batch("300.00", 3, &["120.00", "180.00"]));
    assert!(has_at(&diagnostics, DiagnosticKind::Inconsistent, "Ntry/NtryDtls/Btch/NbOfTxs"));
}

#[test]
fn a_version_02_batch_in_another_currency_has_no_transaction_amounts() {
    // The settlement amounts are not the amounts booked.
    let transactions = "<TxDtls><AmtDtls><TxAmt><Amt Ccy=\"USD\">100.00</Amt></TxAmt></AmtDtls></TxDtls>".repeat(2);
    let entry = format!(
        "<Ntry><Amt Ccy=\"EUR\">184.62</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>BOOK</Sts><NtryDtls>{transactions}</NtryDtls></Ntry>"
    );
    let (statement, _) = statement("camt.053.001.02", &entry);
    assert!(statement.transactions().all(|item| item.amount().is_none()));
}

/// A version-08 debit: a direct debit returned, coded `code`, with the
/// debtor and the creditor (of IBAN `creditor`) named, but without
/// `RtrInf`.
fn returned_direct_debit(code: &str, creditor: &str) -> String {
    format!(
        "<Ntry><Amt Ccy=\"EUR\">49.90</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>\
         <NtryDtls><TxDtls>{code}<RltdPties>\
         <Dbtr><Pty><Nm>Erika Mustermann</Nm></Pty></Dbtr><DbtrAcct><Id><IBAN>DE02120300000000202051</IBAN></Id></DbtrAcct>\
         <Cdtr><Pty><Nm>Max Mustermann</Nm></Pty></Cdtr><CdtrAcct><Id><IBAN>{creditor}</IBAN></Id></CdtrAcct>\
         </RltdPties></TxDtls></NtryDtls></Ntry>"
    )
}

#[test]
fn a_return_known_by_its_code_keeps_the_parties_of_the_original_payment() {
    // The return of a direct debit the owner collected is a debit;
    // its counterparty is the debtor of the original payment, also where
    // the bank sends no RtrInf and says "return" only in the code. (The
    // creditor here is not the statement's account, so that only the code
    // decides.)
    let (plain, _) = statement("camt.053.001.08", &returned_direct_debit("", "GB82WEST12345698765432"));
    assert_eq!(single(entry(&plain, 0)).counterparty().and_then(|party| party.name()), Some("Max Mustermann"));
    for code in [
        "<BkTxCd><Domn><Cd>PMNT</Cd><Fmly><Cd>IDDT</Cd><SubFmlyCd>UPDD</SubFmlyCd></Fmly></Domn></BkTxCd>",
        "<BkTxCd><Prtry><Cd>NRTI+109+9002+901</Cd><Issr>DK</Issr></Prtry></BkTxCd>",
    ] {
        let (statement, _) = statement("camt.053.001.08", &returned_direct_debit(code, "GB82WEST12345698765432"));
        let party = single(entry(&statement, 0)).counterparty().unwrap();
        assert_eq!(party.name(), Some("Erika Mustermann"), "{code}");
    }
}

#[test]
fn the_account_owner_is_never_the_counterparty() {
    // The format-independent guard: without any sign of a return
    // the debit's counterparty would be the creditor, the owner himself.
    let (statement, _) = statement("camt.053.001.08", &returned_direct_debit("", OWN));
    let party = single(entry(&statement, 0)).counterparty().unwrap();
    assert_eq!(party.iban(), Some(&iban("DE02120300000000202051")));
}

#[test]
fn an_entry_of_a_statement_without_a_status_is_booked() {
    // A camt.053 has booked entries only ([DK 7.2]); a report
    // does not say, so its entry is for information.
    let entry_without_status = "<Ntry><Amt Ccy=\"EUR\">1.00</Amt><CdtDbtInd>CRDT</CdtDbtInd></Ntry>";
    let (booked, diagnostics) = statement("camt.053.001.08", entry_without_status);
    assert_eq!(booked.entries()[0].status(), EntryStatus::Booked);
    assert!(has_at(&diagnostics, DiagnosticKind::MissingField, "Ntry/Sts"));
    let (reported, _) = statement("camt.052.001.08", entry_without_status);
    assert_eq!(reported.entries()[0].status(), EntryStatus::Information);
}

#[test]
fn balances_that_the_entries_do_not_explain_are_reported() {
    let balance = |code: &str, amount: &str| {
        format!(
            "<Bal><Tp><CdOrPrtry><Cd>{code}</Cd></CdOrPrtry></Tp><Amt Ccy=\"EUR\">{amount}</Amt><CdtDbtInd>CRDT</CdtDbtInd></Bal>"
        )
    };
    let credit = "<Ntry><Amt Ccy=\"EUR\">10.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts></Ntry>";
    let consistent = format!("{}{}{credit}", balance("OPBD", "100.00"), balance("CLBD", "110.00"));
    assert!(statement("camt.053.001.08", &consistent).1.is_empty());
    let inconsistent = format!("{}{}{credit}", balance("OPBD", "100.00"), balance("CLBD", "120.00"));
    let (_, diagnostics) = statement("camt.053.001.08", &inconsistent);
    assert!(has_at(&diagnostics, DiagnosticKind::Inconsistent, "Stmt/Bal"));
}

#[test]
fn an_unreadable_entry_is_located_and_makes_the_statement_incomplete() {
    // Statement, entry and line are named.
    let entries =
        format!("{}\n<Ntry><Amt Ccy=\"EUR\">x</Amt><CdtDbtInd>CRDT</CdtDbtInd></Ntry>", batch("1.00", 1, &["1.00"]));
    let (statement, diagnostics) = statement("camt.053.001.08", &entries);
    assert!(!statement.is_complete());
    let location = &statement.unreadable()[0].location;
    assert_eq!((location.statement, location.entry, location.line), (Some(0), Some(1), Some(5)));
    assert!(has_at(&diagnostics, DiagnosticKind::Unreadable, "Ntry/Amt"));
}
