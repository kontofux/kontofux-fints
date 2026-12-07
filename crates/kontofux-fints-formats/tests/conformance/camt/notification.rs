//! camt.054, the debit and credit notification: [DK 7.3] describes it by
//! its deviations from camt.053 ("almost identical structure"), and German
//! banks deliver it as a collection file ([DK 7] "Collection files (e.g.
//! direct debit returns, resolution of bulk files)", [DK 7.4] case B) in
//! version 08 ([DK 7] "camt.054.001.08") and, before November 2025, 02.

use kontofux_fints_formats::{DiagnosticKind, EntryStatus, ReadError, camt};

use super::{entry, only, read, read_bytes};
use crate::support::{date, eur, has_at, iban, variant};

const V08: &str = "camt/camt054_v08.xml";
const V02: &str = "camt/camt054_v02.xml";

#[test]
fn a_notification_is_read_into_the_statement_model() {
    // [DK 7.3.3] Ntfctn instead of Stmt, content "identical"; [DK 7.3.5]
    // AddtlNtfctnInf, no Bal ("Not part of camt.054").
    let read = read(V08);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let notification = &read.value[0];
    assert_eq!(notification.id(), Some("NTFCTN-2026-11-19"));
    assert_eq!(notification.sequence(), Some("3"));
    assert_eq!(notification.account().iban(), Some(&iban("DE89370400440532013000")));
    assert_eq!(notification.additional_information(), Some("Sammlerauflösung"));
    assert!(notification.balances().is_empty());
}

#[test]
fn a_notification_itemises_its_batch_in_the_two_level_model() {
    // [DK 7.4]: the batch's amount, dates and reference on the entry, each
    // transaction a TxDtls whose amounts add up to the entry's.
    let notification = only(V08);
    let batch = entry(&notification, 0);
    assert_eq!((batch.status(), batch.amount()), (EntryStatus::Booked, eur(7_500)));
    assert_eq!((batch.booking_date(), batch.bank_reference()), (Some(date(2026, 11, 19)), Some("BANKREF-0054")));
    assert_eq!(batch.batch().and_then(|batch| batch.number_of_transactions()), Some(2));
    let amounts: Vec<_> = batch.transactions().iter().map(|transaction| transaction.amount()).collect();
    assert_eq!(amounts, [Some(eur(3_000)), Some(eur(4_500))]);
    let first = &batch.transactions()[0];
    assert_eq!(first.counterparty().and_then(|party| party.name()), Some("Erika Mustermann"));
    assert_eq!(first.references().mandate_id(), Some("MITGLIED-0001"));
    assert_eq!(first.references().creditor_id(), Some("DE98ZZZ09999999999"));
}

#[test]
fn a_notification_reads_the_same_in_version_02_and_08() {
    // The version-02 batch has its amounts only in AmtDtls/TxAmt; in the
    // account's currency and adding up to the entry, they are the amounts
    // booked (as for camt.053.001.02).
    let old = only(V02);
    let new = only(V08);
    assert_eq!(old.entries().len(), new.entries().len());
    let (old, new) = (entry(&old, 0), entry(&new, 0));
    assert_eq!((old.amount(), old.status(), old.batch()), (new.amount(), new.status(), new.batch()));
    let amounts = |entry: &kontofux_fints_formats::Entry| {
        entry.transactions().iter().map(|transaction| transaction.amount()).collect::<Vec<_>>()
    };
    assert_eq!(amounts(old), amounts(new));
    let parties = |entry: &kontofux_fints_formats::Entry| {
        entry.transactions().iter().map(|transaction| transaction.counterparty().cloned()).collect::<Vec<_>>()
    };
    assert_eq!(parties(old), parties(new));
}

#[test]
fn both_versions_are_supported() {
    for name in ["camt.054.001.08", "camt.054.001.02"] {
        assert!(camt::SUPPORTED.iter().any(|schema| schema.to_string() == name), "{name}");
    }
    let future = variant(V08, "camt.054.001.08", "camt.054.001.13");
    assert_eq!(read_bytes(&future), Err(ReadError::UnsupportedSchema("camt.054.001.13".to_owned())));
}

#[test]
fn an_entry_of_a_notification_without_a_status_is_information() {
    // [DK 7.3.6] Sts [1..1]; a notification carries pending and booked
    // entries ([DK 7.3.3]), so, as in a report, an entry without a status
    // is not known to be on the account.
    let document = variant(V08, "<Sts>\n          <Cd>BOOK</Cd>\n        </Sts>", "");
    let read = read_bytes(&document).unwrap();
    assert!(has_at(&read.diagnostics, DiagnosticKind::MissingField, "Ntry/Sts"));
    assert_eq!(entry(&read.value[0], 0).status(), EntryStatus::Information);
}

#[test]
fn a_pending_or_future_entry_of_a_notification_keeps_its_status() {
    // [DK 7.3.6] "In addition to BOOK, INFO and PDNG are also permissible";
    // FUTR is in the ISO code list for camt.054 ([DK 7.2.6]).
    for (code, status) in [("PDNG", EntryStatus::Pending), ("FUTR", EntryStatus::Future)] {
        let document = variant(V08, "<Cd>BOOK</Cd>", &format!("<Cd>{code}</Cd>"));
        let read = read_bytes(&document).unwrap();
        assert!(read.is_clean(), "{code}: {:?}", read.diagnostics);
        assert_eq!(entry(&read.value[0], 0).status(), status, "{code}");
    }
}
