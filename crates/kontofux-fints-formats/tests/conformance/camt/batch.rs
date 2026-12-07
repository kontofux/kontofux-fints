//! Batch bookings in the two-level model: [DK 7.4] ("Interaction of
//! camt.052 and camt.053 with camt.054 regarding batched transactions"),
//! cases A (itemised in TxDtls) and C (reference to the submitted file),
//! and the batch that is not itemised.

use super::{STATEMENT, entry, only};
use crate::support::eur;

const ITEMISED: usize = 3;
const NOT_ITEMISED: usize = 4;

#[test]
fn a_batch_is_one_entry_with_the_booking_s_own_data() {
    // [DK 7.4]: "Information referring to a complete batch ... is always
    // specified on the Entry level. These are amount, booking date, value
    // date and account servicer reference."
    let statement = only(STATEMENT);
    let batch = entry(&statement, ITEMISED);
    assert_eq!(batch.amount(), eur(-30_000));
    assert_eq!(batch.bank_reference(), Some("BANKREF-0010"));
    assert_eq!(batch.code().booking_text(), Some("SAMMLER-UEBERWEISUNG"));
    assert_eq!(batch.code().proprietary(), Some("NMSC+191"));
}

#[test]
fn the_batch_names_the_document_it_was_submitted_in() {
    // [DK 7.4] case C, [DK 7.1.6] NtryDtls/Btch: MsgId, PmtInfId, NbOfTxs,
    // TtlAmt, CdtDbtInd.
    let statement = only(STATEMENT);
    let batch = entry(&statement, ITEMISED).batch().unwrap();
    assert_eq!(batch.message_id(), Some("MSG-2026-11-17-1"));
    assert_eq!(batch.payment_information_id(), Some("PMTINF-0001"));
    assert_eq!(batch.number_of_transactions(), Some(2));
    assert_eq!(batch.total(), Some(eur(-30_000)));
}

#[test]
fn an_itemised_batch_has_one_transaction_per_item_with_its_own_data() {
    // [DK 7.4] case A: "Every individual item is a <TxDtls> group."
    let statement = only(STATEMENT);
    let items = entry(&statement, ITEMISED).transactions();
    let amounts: Vec<_> = items.iter().map(|item| item.amount()).collect();
    assert_eq!(amounts, [Some(eur(-12_000)), Some(eur(-18_000))]);
    let ids: Vec<_> = items.iter().map(|item| item.references().end_to_end_id()).collect();
    assert_eq!(ids, [Some("SAL-11-001"), Some("SAL-11-002")]);
    let names: Vec<_> = items.iter().map(|item| item.counterparty().and_then(|party| party.name())).collect();
    assert_eq!(names, [Some("Erika Mustermann"), Some("Moritz Muster")]);
    assert!(items.iter().all(|item| item.references().payment_information_id() == Some("PMTINF-0001")));
    assert!(items.iter().all(|item| item.code().gvc() == Some(116)));
    assert!(items.iter().all(|item| item.remittance().purpose_code() == Some("SALA")));
}

#[test]
fn the_items_of_a_batch_add_up_to_the_entry() {
    // [DK 7.4] case A: "<Amt> = sum of all <NtryDtls><TxDtls><Amt>".
    let statement = only(STATEMENT);
    let batch = entry(&statement, ITEMISED);
    let total: i64 =
        batch.transactions().iter().map(|item| item.amount().unwrap().value.to_minor_units(2).unwrap()).sum();
    assert_eq!(total, batch.amount().value.to_minor_units(2).unwrap());
}

#[test]
fn a_batch_has_no_single_transaction_shortcuts() {
    let statement = only(STATEMENT);
    let batch = entry(&statement, ITEMISED);
    assert!(batch.details().is_none());
    assert!(batch.counterparty().is_none());
    assert!(batch.remittance().unstructured().is_empty());
}

#[test]
fn a_batch_that_is_not_itemised_keeps_its_count_and_one_transaction_code() {
    // [DK 7.4]: "If the batch is not itemised here, SWIFT TX code and GVC
    // of the batched transactions will be specified in the first and only
    // repeating sequence of the TransactionDetails"; NumberOfTransactions
    // "provided this piece of information is available".
    let statement = only(STATEMENT);
    let batch = entry(&statement, NOT_ITEMISED);
    assert_eq!(batch.amount(), eur(45_200));
    assert_eq!(batch.batch().unwrap().number_of_transactions(), Some(3));
    assert_eq!(batch.batch().unwrap().message_id(), None);
    let only = batch.details().unwrap();
    assert_eq!((only.amount(), only.code().gvc()), (None, Some(194)));
}

#[test]
fn the_flat_view_lists_every_transaction_with_its_entry() {
    // The flat view of the two levels (model, "Two levels"): one item per
    // transaction, the amount of an item that has none being its entry's.
    let statement = only(STATEMENT);
    let amounts: Vec<_> = statement.transactions().map(|item| item.amount()).collect();
    assert_eq!(
        amounts,
        [
            Some(eur(15_534)),
            Some(eur(-2_050)),
            Some(eur(2_050)),
            Some(eur(-12_000)),
            Some(eur(-18_000)),
            Some(eur(45_200)),
        ]
    );
    let references: Vec<_> = statement.transactions().map(|item| item.entry().bank_reference()).collect();
    assert_eq!(references[3..5], [Some("BANKREF-0010"), Some("BANKREF-0010")]);
}
