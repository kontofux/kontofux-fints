//! SEPA-Übertrag [Messages C.10.2.8.2] at a bank that needs no TAN for it
//! (`business/internal-bank/`, HIPINS `HKCUB:N`, `HKCUM:N`): the list of the
//! recipients in two pages [Formals B.6.3], and the transfer to one of them,
//! executed on arrival.

use kontofux_fints::op::{InternalTransfer, Paged, RecipientAccounts};
use kontofux_fints::state::{Availability, Service, TanNeed};

use super::{account, bank, document};
use crate::business::values::touchdown;
use crate::dialogs::codes;

#[test]
fn hkcub_lists_the_recipients_and_hkcum_transfers_without_a_tan() {
    let mut session = bank(
        vector!("business/internal-bank/01-bpd.response.fints"),
        vector!("business/internal-bank/02-sync.request.fints"),
        vector!("business/internal-bank/03-login.request.fints"),
        vector!("business/internal-bank/03-login.response.fints"),
    );
    let known = session.state.user().unwrap().accounts()[0].clone();
    assert_eq!(
        session.state.capabilities().service(Service::InternalTransfer, Some(&known)),
        Availability::Offered { tan: TanNeed::NotRequired }
    );

    let request = RecipientAccounts::of(account());
    let first = session.execute(
        request.clone(),
        vector!("business/internal-list/02-page.request.fints"),
        vector!("business/internal-list/02-page.response.fints"),
    );
    let first = session.accepted(first);
    let point = first.touchdown().cloned().expect("a touchdown");
    assert_eq!(point, touchdown("CUB-PAGE-2"));
    let second = session.execute(
        request.continue_from(point),
        vector!("business/internal-list/03-page.request.fints"),
        vector!("business/internal-list/03-page.response.fints"),
    );
    let second = session.accepted(second);
    assert_eq!(second.touchdown(), None);

    let savings = &first.value()[0];
    assert_eq!(savings.account().iban().map(|iban| iban.as_str()), Some("DE79000000001234567890"));
    assert_eq!((savings.name(), savings.second_name()), (Some("Erika Mustermann"), None));
    assert_eq!((savings.account_kind(), savings.product_name()), (Some(10), Some("Tagesgeld")));
    let shared = &second.value()[0];
    assert_eq!((shared.name(), shared.second_name()), (Some("Erika Mustermann"), Some("Max Mustermann")));
}

#[test]
fn hkcum_goes_out_without_hktan_and_is_accepted_by_its_own_code() {
    // HIPINS exempts HKCUM: no HKTAN, no challenge. 0010 for the order is
    // the bank's acceptance [Messages C.10.2.8.2.2].
    let mut session = bank(
        vector!("business/internal-bank/01-bpd.response.fints"),
        vector!("business/internal-bank/02-sync.request.fints"),
        vector!("business/internal-bank/03-login.request.fints"),
        vector!("business/internal-bank/03-login.response.fints"),
    );
    let receipt = session.execute(
        InternalTransfer::new(account(), document()),
        vector!("business/internal-transfer/02-order.request.fints"),
        vector!("business/internal-transfer/02-order.response.fints"),
    );
    let receipt = session.accepted(receipt);
    assert_eq!(codes(receipt.feedback()), [10, 10, 3070]);
    assert_eq!(receipt.value().processing_reference(), Some("CUM-0001"));
    assert_eq!(receipt.value().order_id(), None);
}
