//! The user's exemption orders [Messages C.9.1] at a bank that keeps them
//! (`business/exempt-bank/`): the list without a TAN, then an order
//! submitted, one changed and one deleted, each with a TAN.

use kontofux_fints::op::{
    ChangeExemptionOrder, CreateExemptionOrder, DeleteExemptionOrder, ExemptionAccounts, ExemptionKind,
    ExemptionOrderDetails, ExemptionOrders, MaritalStatus,
};
use kontofux_fints::types::Amount;

use super::{account, bank, tan_challenge};
use crate::business::values::date;
use crate::dialogs::codes;

#[test]
fn the_list_is_read_and_an_order_submitted_changed_and_deleted() {
    let mut session = bank(
        vector!("business/exempt-bank/01-bpd.response.fints"),
        vector!("business/exempt-bank/02-sync.request.fints"),
        vector!("business/exempt-bank/03-login.request.fints"),
        vector!("business/exempt-bank/03-login.response.fints"),
    );
    let euros = |value| Amount::eur(value).unwrap();
    let listed = session.execute(
        ExemptionOrders::all().in_years([2026, 2027]),
        vector!("business/exempt-list/02-list.request.fints"),
        vector!("business/exempt-list/02-list.response.fints"),
    );
    let listed = session.accepted(listed).into_value();
    let [order, certificate] = listed.as_slice() else { panic!("{listed:?}") };
    assert_eq!((order.kind(), order.valid_from(), order.valid_to()), (ExemptionKind::Order, date(2026, 1, 1), None));
    assert_eq!((order.amount(), order.remaining()), (Some(euros("801")), Some(euros("675.5"))));
    assert_eq!((order.used(), order.submitted()), (Some(euros("125.5")), Some(date(2025, 12, 15))));
    assert_eq!(order.marital_status(), Some(MaritalStatus::Single));
    let ExemptionAccounts::ExceptFor(accounts) = order.accounts() else { panic!("{order:?}") };
    assert_eq!(accounts[0].number(), Some("1234567891"));
    assert_eq!((certificate.kind(), certificate.amount()), (ExemptionKind::Certificate, None));
    assert_eq!((certificate.tax_office_number(), certificate.id()), (Some("NV-4711"), None));

    let joint = ExemptionOrderDetails::new(euros("1000"), date(2027, 1, 1), MaritalStatus::MarriedJointly)
        .until(date(2027, 12, 31))
        .with_partner_consent();
    let challenge = tan_challenge::<CreateExemptionOrder>(session.execute(
        CreateExemptionOrder::new(account(), joint),
        vector!("business/exempt-create/03-order.request.fints"),
        vector!("business/exempt-create/03-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/exempt-create/04-tan.request.fints"),
        vector!("business/exempt-create/04-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(codes(receipt.feedback()), [10, 20]);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("FSA-0002"), "the new order");

    let lower = ExemptionOrderDetails::new(euros("500"), date(2026, 1, 1), MaritalStatus::Single);
    let challenge = tan_challenge::<ChangeExemptionOrder>(session.execute(
        ChangeExemptionOrder::new(account(), order, lower),
        vector!("business/exempt-change/05-order.request.fints"),
        vector!("business/exempt-change/05-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/exempt-change/06-tan.request.fints"),
        vector!("business/exempt-change/06-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("FSA-0001"), "the order changed");

    let challenge = tan_challenge::<DeleteExemptionOrder>(session.execute(
        DeleteExemptionOrder::new(account(), order),
        vector!("business/exempt-delete/07-order.request.fints"),
        vector!("business/exempt-delete/07-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/exempt-delete/08-tan.request.fints"),
        vector!("business/exempt-delete/08-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("FSA-0001"), "the order deleted");
}
