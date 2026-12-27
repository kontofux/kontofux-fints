//! The payer's side of direct debits [Messages C.10.2.5.2, C.10.2.5.3] at a
//! bank that takes them back (`business/return-bank/`): the list for a
//! period without a TAN, and the return of the listed debit with one.

use kontofux_fints::op::{ReturnDirectDebit, ReturnReason, ReturnableDebits};
use kontofux_fints::types::Amount;

use super::{account, bank, tan_challenge};
use crate::business::values::date;
use crate::dialogs::codes;

#[test]
fn a_listed_debit_is_returned_with_everything_the_bank_said_of_it() {
    let mut session = bank(
        vector!("business/return-bank/01-bpd.response.fints"),
        vector!("business/return-bank/02-sync.request.fints"),
        vector!("business/return-bank/03-login.request.fints"),
        vector!("business/return-bank/03-login.response.fints"),
    );
    let returns = session.state.capabilities().debit_returns().expect("HIDSWS");
    assert_eq!(
        (returns.order_data_required, returns.price, returns.period_allowed, returns.retention_days),
        (false, Some(Amount::eur("3.5").unwrap()), true, Some(56))
    );

    let request = ReturnableDebits::of(account()).since(date(2026, 11, 1)).until(date(2026, 11, 30));
    let listed = session.execute(
        request,
        vector!("business/return-list/02-list.request.fints"),
        vector!("business/return-list/02-list.response.fints"),
    );
    let listed = session.accepted(listed).into_value();
    let debit = &listed[0];
    assert_eq!((debit.booked(), debit.amount()), (date(2026, 11, 30), Amount::eur("49.90").unwrap()));
    assert_eq!((debit.creditor_name(), debit.is_returned()), (Some("Sportverein Muster"), false));
    assert_eq!(debit.transaction_code(), Some("NDDT+105"));

    let order = ReturnDirectDebit::new(debit).because(ReturnReason::Disputed);
    let challenge = tan_challenge::<ReturnDirectDebit>(session.execute(
        order,
        vector!("business/return-debit/03-order.request.fints"),
        vector!("business/return-debit/03-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/return-debit/04-tan.request.fints"),
        vector!("business/return-debit/04-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(codes(receipt.feedback()), [10, 20]);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("DSB-0001"), "the debit returned");
}
