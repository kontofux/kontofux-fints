//! The versions the reader supports and the documents it refuses: the
//! reader's contract (`kontofux_fints_formats::camt`, "Versions and other
//! documents"); FinTS names the camt version in its parameter data
//! ([Messages C.2.3.1.1.1] "camt-Format laut BPD").

use kontofux_fints_formats::{BalanceKind, EntryStatus, Read, ReadError, Statement, Transaction};

use super::{entry, only, read, read_bytes, single};
use crate::support::{date, eur, variant, vector};

#[test]
fn a_report_reads_the_same_in_version_02_and_08() {
    // camt.052.001.02 and camt.052.001.08 differ in spelling (BIC/BICFI,
    // Sts/Sts/Cd, Dbtr/Nm vs Dbtr/Pty/Nm, AmtDtls/TxAmt vs TxDtls/Amt) and
    // in the code of the opening balance (PRCD before, OPBD in the DK's
    // version 08 profile, [DK 7.1.5]: "a code change only"), not in
    // meaning: the vectors carry the same content. AmtDtls/TxAmt is the
    // settlement amount, not the amount booked ([DK 3.9 7.1.7.2]):
    // version 02 keeps it as such, and the flat view of a single
    // transaction shows the entry's amount in both.
    let old = read("camt/camt052_v02.xml");
    let new = read("camt/camt052_v08.xml");
    assert_eq!(flat(&old), flat(&new));
    assert_eq!(old.value[0].balances(), new.value[0].balances());
    assert!(old.is_clean() && new.is_clean());
    let settled = single(entry(&old.value[0], 1));
    assert_eq!((settled.amount(), settled.settlement_amount()), (None, Some(eur(1_200))));
}

/// What the flat view says of every transaction of a document.
fn flat(read: &Read<Vec<Statement>>) -> Vec<String> {
    let line = |item: Transaction<'_>| {
        let party = item.counterparty().map(|party| (party.name(), party.iban().map(|iban| iban.as_str())));
        format!(
            "{:?} {:?} {:?} {party:?}",
            item.amount(),
            item.remittance().unstructured(),
            item.references().end_to_end_id()
        )
    };
    read.value.iter().flat_map(Statement::transactions).map(line).collect()
}

#[test]
fn a_report_has_its_entries_details_and_information() {
    // [DK 7.2.5] Rpt; [DK 7.2.6] Ntry as in camt.053; AddtlRptInf.
    let report = only("camt/camt052_v08.xml");
    assert_eq!(report.id(), Some("RPT-2026-11-19"));
    assert_eq!(report.sequence(), Some("7"));
    assert_eq!(report.additional_information(), Some("Umsatzabfrage"));
    let credit = single(entry(&report, 0));
    assert_eq!(credit.references().end_to_end_id(), None, "NOTPROVIDED is no reference");
    assert_eq!(credit.remittance().unstructured(), ["Erstattung", "Auslagen Oktober"]);
    let debit = single(entry(&report, 1));
    assert_eq!(debit.amount(), Some(eur(-1_200)));
    assert_eq!(debit.remittance().creditor_reference(), Some("RF18539007547034"));
    assert!(debit.remittance().unstructured().is_empty());
}

#[test]
fn a_batch_reads_the_same_in_version_02_and_08() {
    // camt.053.001.02 has the transaction amount in AmtDtls/TxAmt/Amt and no
    // CdtDbtInd of its own: the entry's indicator signs it.
    // As the settlement amounts of the batch are in the account's currency
    // and add up to the amount booked, they are the transactions' amounts.
    let old = only("camt/camt053_v02.xml");
    let new = only("camt/camt053_v08.xml");
    assert_eq!(old.entries().len(), 1);
    let amounts = |entry: &kontofux_fints_formats::Entry| {
        entry.transactions().iter().map(|transaction| transaction.amount()).collect::<Vec<_>>()
    };
    assert_eq!(amounts(entry(&old, 0)), amounts(entry(&new, 3)));
    assert_eq!(amounts(entry(&old, 0)), [Some(eur(-12_000)), Some(eur(-18_000))]);
    assert_eq!(entry(&old, 0).batch(), entry(&new, 3).batch());
    assert_eq!(old.sequence(), Some("42"), "LglSeqNb where there is no ElctrncSeqNb");
}

#[test]
fn pending_entries_of_a_report_are_pending() {
    // [DK 7.2.6] camt.052: "In addition to BOOK, INFO and PDNG are also
    // permissible"; PDNG: "The corresponding entry is not yet final"; FinTS
    // delivers them as camt.052 ([Messages C.2.3.1.1.1]).
    let report = only("camt/camt052_v08_pending.xml");
    let pending = entry(&report, 0);
    assert_eq!(pending.status(), EntryStatus::Pending);
    assert_eq!((pending.booking_date(), pending.value_date()), (None, Some(date(2026, 11, 20))));
    assert_eq!(pending.amount(), eur(-3_500));
    assert!(report.balances().is_empty());
}

#[test]
fn an_entry_for_information_only_is_information() {
    // [DK 7.2.6] INFO: "This entry is for information only. There is no
    // booked entry for the account."
    let document = variant("camt/camt052_v08_pending.xml", "<Cd>PDNG</Cd>", "<Cd>INFO</Cd>");
    let report = read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(entry(&report, 0).status(), EntryStatus::Information);
}

#[test]
fn a_status_in_the_banks_own_term_is_its_code_or_unknown() {
    // `Sts` is a choice of `Cd` and `Prtry`: a bank that writes the code
    // into the second means the code.
    let status = |term: &str| {
        let own = format!("<Prtry>{term}</Prtry>");
        let read = read_bytes(&variant("camt/camt052_v08_pending.xml", "<Cd>PDNG</Cd>", &own)).unwrap();
        (entry(&read.value[0], 0).status(), read.diagnostics.len())
    };
    assert_eq!(status("BOOK"), (EntryStatus::Booked, 0));
    assert_eq!(status("PDNG"), (EntryStatus::Pending, 0));
    assert_eq!(status("INFO"), (EntryStatus::Information, 0));
    assert_eq!(status("FUTR"), (EntryStatus::Future, 0));
    assert_eq!(status("VORGEMERKT"), (EntryStatus::Information, 1), "unknown, and reported");
}

#[test]
fn a_future_entry_is_future() {
    // [DK 7.2.6] FUTR: "Entry is on the books of the account servicer and
    // value will be applied to the account owner at a future date and
    // time" (an ISO code for camt.052 and camt.054 the DK does not use): a
    // known code, neither booked nor merely pending.
    let document = variant("camt/camt052_v08_pending.xml", "<Cd>PDNG</Cd>", "<Cd>FUTR</Cd>");
    let read = read_bytes(&document).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    assert_eq!(entry(&read.value[0], 0).status(), EntryStatus::Future);
}

#[test]
fn each_page_of_a_statement_is_one_statement() {
    // [DK 7.1.5] StmtPgntn: a statement over several pages, each a Stmt.
    let pages = read("camt/camt053_v08_pages.xml").value;
    let ids: Vec<_> = pages.iter().map(|page| page.id()).collect();
    assert_eq!(ids, [Some("STMT-43-1"), Some("STMT-43-2")]);
    let entries: Vec<_> = pages.iter().map(|page| entry(page, 0).amount()).collect();
    assert_eq!(entries, [eur(1_010), eur(-1_000)]);
    assert!(entry(&pages[0], 0).transactions().is_empty(), "an entry without details");
}

#[test]
fn the_balances_between_the_pages_of_a_statement_are_interim() {
    // [DK 7.1.5] "Transgression of the segmentation size": first message
    // OPBD and CLBD with sub-type INTM, last message OPBD with sub-type INTM
    // and CLBD.
    let pages = read("camt/camt053_v08_pages.xml").value;
    let kinds = |index: usize| pages[index].balances().iter().map(|balance| balance.kind()).collect::<Vec<_>>();
    assert_eq!(kinds(0), [BalanceKind::Opening, BalanceKind::InterimClosing]);
    assert_eq!(kinds(1), [BalanceKind::InterimOpening, BalanceKind::Closing]);
    assert_eq!(pages[1].balances()[0].amount(), eur(160_000));
}

#[test]
fn another_version_of_the_message_is_refused_by_name() {
    let result = read_bytes(&vector("camt/camt052_v05.xml"));
    assert_eq!(result, Err(ReadError::UnsupportedSchema("camt.052.001.05".to_owned())));
}

#[test]
fn another_message_is_not_recognised() {
    assert_eq!(read_bytes(&vector("pain001/single_v09.xml")), Err(ReadError::NotRecognised));
    assert_eq!(read_bytes(&vector("pain002/rejected_v10.xml")), Err(ReadError::NotRecognised));
}

#[test]
fn a_document_of_another_namespace_or_none_is_not_recognised() {
    assert_eq!(read_bytes(&vector("camt/foreign_namespace.xml")), Err(ReadError::NotRecognised));
    let without = br#"<?xml version="1.0"?><Document><BkToCstmrStmt/></Document>"#;
    assert_eq!(read_bytes(without), Err(ReadError::NotRecognised));
    assert_eq!(read_bytes(&vector("mt940/statement.sta")), Err(ReadError::NotRecognised));
}
