//! The user's trusted payees [Messages C.11.4] at a bank that keeps them
//! (`business/trust-bank/`): the list without a TAN, then an entry added,
//! one changed and one removed, each with a TAN.

use kontofux_fints::op::{AddTrustedPayee, ChangeTrustedPayee, RemoveTrustedPayee, TrustedPayeeDetails, TrustedPayees};

use super::{account, bank, tan_challenge};
use crate::business::values::{PAYEE_IBAN, iban};
use crate::dialogs::codes;

#[test]
fn the_list_is_read_and_an_entry_added_changed_and_removed() {
    let mut session = bank(
        vector!("business/trust-bank/01-bpd.response.fints"),
        vector!("business/trust-bank/02-sync.request.fints"),
        vector!("business/trust-bank/03-login.request.fints"),
        vector!("business/trust-bank/03-login.response.fints"),
    );
    let changes = session.state.capabilities().trusted_payee_changes().expect("HIPWAS");
    assert_eq!((changes.entry_name, changes.name, changes.account), (true, true, false));

    let listed = session.execute(
        TrustedPayees::of(account()),
        vector!("business/trust-list/02-list.request.fints"),
        vector!("business/trust-list/02-list.response.fints"),
    );
    let listed = session.accepted(listed).into_value();
    let landlord = &listed[0];
    assert_eq!((landlord.entry_name(), landlord.name()), (Some("Miete"), Some("Max Vermieter")));
    assert_eq!(landlord.account().and_then(|account| account.iban()), Some(&iban(PAYEE_IBAN)));

    let power = TrustedPayeeDetails::new("Stadtwerke Muster", iban("DE79000000001234567890")).called("Strom");
    let challenge = tan_challenge::<AddTrustedPayee>(session.execute(
        AddTrustedPayee::new(account(), power),
        vector!("business/trust-add/03-order.request.fints"),
        vector!("business/trust-add/03-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/trust-add/04-tan.request.fints"),
        vector!("business/trust-add/04-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(codes(receipt.feedback()), [10, 20]);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("PWB-0002"), "the new entry");

    // The bank lets the names be changed and not the account, so the order
    // names the names alone.
    let renamed = TrustedPayeeDetails::new("Max Vermieter", iban(PAYEE_IBAN)).called("Miete 2027");
    let challenge = tan_challenge::<ChangeTrustedPayee>(session.execute(
        ChangeTrustedPayee::new(account(), landlord, renamed),
        vector!("business/trust-change/05-order.request.fints"),
        vector!("business/trust-change/05-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/trust-change/06-tan.request.fints"),
        vector!("business/trust-change/06-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("PWB-0001"), "the entry changed");

    let challenge = tan_challenge::<RemoveTrustedPayee>(session.execute(
        RemoveTrustedPayee::new(account(), landlord),
        vector!("business/trust-remove/07-order.request.fints"),
        vector!("business/trust-remove/07-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/trust-remove/08-tan.request.fints"),
        vector!("business/trust-remove/08-tan.response.fints"),
    );
    let receipt = session.accepted(progress);
    assert_eq!(receipt.value().order_id().map(|id| id.as_str()), Some("PWB-0001"), "the entry removed");
}
