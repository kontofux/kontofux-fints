//! A prepared order of `kontofux-fints-banking` read from untrusted bytes
//! (`PreparedOrder::from_bytes`): as every kind of order, from bytes that
//! are a patched known-good order or anything else. An order that reads is
//! written again into bytes that read back as the same order.
//!
//! The function is the fuzz target's body: it never panics on any input
//! except to report a broken invariant.

use std::sync::OnceLock;

use kontofux_fints_banking::blocking::Bank;
use kontofux_fints_banking::ops::{
    AddTrustedPayee, BatchDirectDebit, BatchTransfer, ChangeExemptionOrder, ChangeTrustedPayee, CreateExemptionOrder,
    CreateStandingOrder, CreditTransfer, DeleteExemptionOrder, DirectDebit, InternalTransfer, ModifyScheduledTransfer,
    ModifyStandingOrder, RemoveTrustedPayee, ReturnDirectDebit, ScheduledTransfer,
};
use kontofux_fints_banking::{PreparedOrder, Request, Speed, Transfer};
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::env::FixedClock;
use kontofux_fints_testkit::fixtures;

use crate::Input;

/// `prepared_order`: the bytes (or the patch of the known-good transfer)
/// read as every kind of order.
pub fn prepared_order(data: &[u8]) {
    let Some(input) = Input::split(data) else { return };
    let bytes = input.bytes(golden());
    read::<CreditTransfer>(&bytes);
    read::<InternalTransfer>(&bytes);
    read::<ScheduledTransfer>(&bytes);
    read::<ModifyScheduledTransfer>(&bytes);
    read::<BatchTransfer>(&bytes);
    read::<CreateStandingOrder>(&bytes);
    read::<ModifyStandingOrder>(&bytes);
    read::<DirectDebit>(&bytes);
    read::<BatchDirectDebit>(&bytes);
    read::<ReturnDirectDebit>(&bytes);
    read::<AddTrustedPayee>(&bytes);
    read::<ChangeTrustedPayee>(&bytes);
    read::<RemoveTrustedPayee>(&bytes);
    read::<CreateExemptionOrder>(&bytes);
    read::<ChangeExemptionOrder>(&bytes);
    read::<DeleteExemptionOrder>(&bytes);
}

/// Reads `bytes` as an `O`; whether they were accepted. One that is is
/// written again, and that reads back with the same summary and document.
pub fn read<O: Request + PartialEq + std::fmt::Debug>(bytes: &[u8]) -> bool {
    let Ok(order) = PreparedOrder::<O>::from_bytes(bytes) else { return false };
    let again = PreparedOrder::<O>::from_bytes(&order.to_bytes()).expect("a written order reads back");
    assert_eq!(again.summary(), order.summary(), "the summary changed on the way back");
    assert_eq!(again.order(), order.order(), "the document changed on the way back");
    true
}

/// A transfer with a converted purpose, prepared at the mock bank.
pub fn golden() -> &'static [u8] {
    static GOLDEN: OnceLock<Vec<u8>> = OnceLock::new();
    GOLDEN.get_or_init(|| {
        let mock = MockBank::new(Scenario::new());
        let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
        let credentials = fixtures::credentials();
        let _ = bank.synchronize(&credentials).expect("synchronize");
        bank.select_tan_method(fixtures::tan_method()).expect("a TAN method");
        let account = bank.known_accounts().first().expect("an account").clone();
        let transfer = Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), fixtures::euros(1250))
            .purpose("Rechnung für Café")
            .end_to_end_id("RE-1");
        bank.prepare_transfer(&account, &transfer, Speed::Standard).expect("a prepared transfer").to_bytes()
    })
}
