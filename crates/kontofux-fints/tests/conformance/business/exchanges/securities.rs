//! The securities business [Messages C.4] in the world of the securities
//! bank (`tests/vectors/business/securities-bank/`, BPD 22): HIPINS asks
//! for a TAN for the orders (HKWPO, HKWOA, HKWPS) and not for reading
//! (HKWPD, HKWDU, HKWSO); the UPD hold the giro account and the depot
//! `9900000001` (Kontoart 50) with the securities transactions.
//!
//! | Scenario | Messages | Source |
//! |---|---|---|
//! | depot statement | HKWPD 6 → 3040 `WPD-PAGE-2`, first MT 535 fragment (cut inside a field); HKWPD with the touchdown → 0020, the rest | [Messages C.4.3.1], [Formals B.6.3] |
//! | depot turnovers | HKWDU 5 for November → HIWDU with an MT 536 | [Messages C.4.3.2] |
//! | order | HKWPO 5 with the MT 502 + HKTAN process 4 → 0030, challenge; TAN → 0010, HIWPO `WPO-0001`/`4711`, status 1 | [Messages C.4.1.2.3], [PINTAN B.4.2.1.1] |
//! | held back (3060) | the order → challenge; TAN → 3060, HIWPO `J` `WPO-0001` with the reason; the confirmation (HKWPO with `WPO-0001` and the MT 502) → challenge; TAN → 0010, HIWPO status 1 | [Messages C.4 "Angemessenheit", C.4.1.2.3] |
//! | order status | HKWSO 5 ("Orderauskunft gewünscht" empty: not allowed by HIWSOS) → two HIWSO | [Messages C.4.2.2.3] |
//! | cancellation | HKWPS 3 + HKTAN → challenge; TAN → 0020, HIWPS status 5 | [Messages C.4.1.4] |

use kontofux_fints::dialog::{Authenticated, Dialog};
use kontofux_fints::op::{
    CancelSecuritiesOrder, DepotStatement, DepotTransactions, Paged, PayloadFormat, SecuritiesOrder,
    SecuritiesOrderRef, SecuritiesOrderStatus, SecuritiesOrders,
};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{AccountRef, OrderId, OrderNumber, SegmentId, TanMethodId};

use super::{Session, fetch_bpd, synchronize, tan_challenge};
use crate::business::values::{date, time, touchdown};
use crate::dialogs::{built, codes, done, exchange};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};

/// The MT 535 of the statement, as the bank cuts it into two pages.
const HOLDINGS: [&[u8]; 2] = [
    b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:20C::SEME//NONREF\r\n:23G:NEWM\r\n:98A::STAT//20261203\r\n\
:22F::STTY//CUST\r\n:97A::SAFE//12345678/9900000001\r\n:17B::ACTI//Y\r\n:16S:GENL\r\n:16R:FIN\r\n\
:35B:ISIN DE000TEST001\r\n/DE/TEST01\r\nBeispiel AG Namen",
    b"saktien\r\n:93B::AGGR//UNIT/25,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/25,\r\n:16S:SUBBAL\r\n:16S:FIN\r\n-",
];

/// The MT 502 of the order.
const MT502: &[u8] = b"\r\n:16R:GENL\r\n:20C::SEME//ORDER'1+2\r\n:23G:NEWM\r\n:16S:GENL\r\n-";

/// Logged in at the securities bank: BPD 22, the login answered with 3076
/// and the UPD with the depot [Formals C.3.2.3].
fn securities_bank() -> Session {
    let mut state = AccessState::new();
    fetch_bpd(&mut state, vector!("business/securities-bank/01-bpd.response.fints"));
    synchronize(&mut state, vector!("business/securities-bank/02-sync.request.fints"));
    state.select_tan_method(TanMethodId::new(912).unwrap()).unwrap();
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), &state, &credentials(), &mut env(&mut entropy)));
    let request = vector!("business/securities-bank/03-login.request.fints");
    let response = vector!("business/securities-bank/03-login.response.fints");
    let opened = done(exchange(transmit, request, response, &mut state, &mut entropy));
    Session { state, dialog: Some(opened.dialog), entropy }
}

/// The depot as the user parameter data name it: the account that permits
/// HKWPD.
fn depot(session: &Session) -> AccountRef {
    let user = session.state.user().expect("UPD installed");
    let depot = user.accounts().iter().find(|account| account.permits(SegmentId::from_static("HKWPD")));
    depot.expect("the UPD have a depot").reference().clone()
}

#[test]
fn the_depot_is_an_account_of_the_user_parameter_data_without_iban() {
    // [Formals E.3] HIUPD of the depot: Kontoart 50, no IBAN, the
    // securities transactions allowed.
    let session = securities_bank();
    let depot = depot(&session);
    assert_eq!((depot.number(), depot.iban()), (Some("9900000001"), None));
}

#[test]
fn hkwpd_pages_through_the_holdings() {
    // [Messages C.4.3.1] HKWPD without HKTAN (HIPINS `HKWPD:N`); 3040 with
    // the touchdown point, which the next request repeats [Formals B.6.3].
    let mut session = securities_bank();
    let request = DepotStatement::of(depot(&session));
    let first = session.execute(
        request.clone(),
        vector!("business/securities-depot/02-page.request.fints"),
        vector!("business/securities-depot/02-page.response.fints"),
    );
    let first = session.accepted(first);
    assert_eq!(first.touchdown(), Some(&touchdown("WPD-PAGE-2")));
    let fragment = first.value().holdings.clone().expect("a fragment");
    assert_eq!((fragment.format(), fragment.bytes()), (&PayloadFormat::Mt535, HOLDINGS[0]));
    let second = session.execute(
        request.continue_from(touchdown("WPD-PAGE-2")),
        vector!("business/securities-depot/03-page.request.fints"),
        vector!("business/securities-depot/03-page.response.fints"),
    );
    let second = session.accepted(second);
    assert_eq!(second.touchdown(), None);
    assert_eq!(second.value().holdings.as_ref().expect("the rest").bytes(), HOLDINGS[1]);
    assert_eq!(codes(second.feedback()), [10, 20]);
}

#[test]
fn hkwdu_reads_the_turnovers_of_a_period() {
    // [Messages C.4.3.2] Alle Depots N, Zeitraum von, Zeitraum bis.
    let mut session = securities_bank();
    let request = DepotTransactions::of(depot(&session)).since(date(2026, 11, 1)).until(date(2026, 11, 30));
    let progress = session.execute(
        request,
        vector!("business/securities-turnovers/02-turnovers.request.fints"),
        vector!("business/securities-turnovers/02-turnovers.response.fints"),
    );
    let reply = session.accepted(progress);
    let document = reply.into_value().transactions.expect("an MT 536");
    assert_eq!(document.format(), &PayloadFormat::Mt536);
    assert!(document.bytes().starts_with(b"\r\n:16R:GENL") && document.bytes().ends_with(b"\r\n-"));
}

#[test]
fn hkwpo_is_authorised_with_a_tan_and_returns_the_order_identifiers() {
    // [Messages C.4.1.2.3] HKWPO with the MT 502, no identifiers on the
    // first submission; [PINTAN B.4.2.1.1] HKTAN process 4, then process 2
    // with the TAN; HIWPO refers to that HKTAN.
    let mut session = securities_bank();
    let challenge = tan_challenge(session.execute(
        SecuritiesOrder::new(depot(&session), MT502.to_vec()),
        vector!("business/securities-order/02-order.request.fints"),
        vector!("business/securities-order/02-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/securities-order/03-tan.request.fints"),
        vector!("business/securities-order/03-tan.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 10]);
    let receipt = reply.into_value();
    assert!(!receipt.resend_required());
    assert_eq!(
        (receipt.order_id().map(OrderId::as_str), receipt.order_number().map(OrderNumber::as_str)),
        (Some("WPO-0001"), Some("4711"))
    );
    assert_eq!(receipt.status(), Some(SecuritiesOrderStatus::Recorded));
    assert_eq!(
        receipt.reference(),
        Some(
            SecuritiesOrderRef::by_id(OrderId::new("WPO-0001").unwrap()).with_number(OrderNumber::new("4711").unwrap())
        )
    );
}

#[test]
fn an_order_held_back_with_3060_is_confirmed_by_resending_it_with_its_id() {
    // [Messages C.4 "Angemessenheit"]: the bank warns by "Einstellen des
    // Wertes ‚J’ im Feld ‚Erneutes Senden erforderlich’, der Beschreibung des
    // Mangels in dem Feld „Auftragsbezogene Informationen“ und einer
    // Auftragsidentifikation" with code 3060; "Das Kundenprodukt hat den
    // Auftrag nach Bestätigung des Kunden unverändert erneut einzureichen"
    // [Messages C.4.1.2.3 "Auftragsidentifikation"; "Wertpapierorder": with
    // "J" the MT 502 is sent again]. BPD 22 do not make the important
    // information mandatory: the confirmation names none.
    let mut session = securities_bank();
    let challenge = tan_challenge(session.execute(
        SecuritiesOrder::new(depot(&session), MT502.to_vec()),
        vector!("business/securities-confirm/02-order.request.fints"),
        vector!("business/securities-confirm/02-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/securities-confirm/03-tan.request.fints"),
        vector!("business/securities-confirm/03-tan.response.fints"),
    );
    let held = session.accepted(progress);
    assert_eq!(codes(held.feedback()), [3060, 3060]);
    let receipt = held.into_value();
    assert!(receipt.resend_required());
    assert_eq!(
        (receipt.order_id().map(OrderId::as_str), receipt.order_number().map(OrderNumber::as_str), receipt.status()),
        (Some("WPO-0001"), None, None)
    );
    assert_eq!(receipt.information(), Some("Die Order ist nach Ihren Angaben nicht angemessen."));
    assert!(receipt.important_information().is_empty());

    // The user has read the warning and confirms: the same order again.
    let confirmation = SecuritiesOrder::new(depot(&session), MT502.to_vec()).confirming(&receipt);
    let challenge = tan_challenge(session.execute(
        confirmation,
        vector!("business/securities-confirm/04-confirm.request.fints"),
        vector!("business/securities-confirm/04-confirm.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/securities-confirm/05-tan.request.fints"),
        vector!("business/securities-confirm/05-tan.response.fints"),
    );
    let confirmed = session.accepted(progress);
    assert_eq!(codes(confirmed.feedback()), [10, 10]);
    assert!(!confirmed.value().resend_required());
    assert_eq!(
        (confirmed.value().order_id().map(OrderId::as_str), confirmed.value().order_number().map(OrderNumber::as_str)),
        (Some("WPO-0001"), Some("4711"))
    );
    assert_eq!(confirmed.value().status(), Some(SecuritiesOrderStatus::Recorded));
}

#[test]
fn an_order_held_back_with_3060_needs_the_users_confirmation_until_confirmed() {
    // [Messages C.4 "Angemessenheit"]: "Erst durch explizite Bestätigung der
    // Order … darf der Auftrag ausgeführt werden". The 3060 of the answer to
    // the TAN (the bank checks the order once it is authorised) holds it
    // back; the confirmed order is not held back any more.
    let mut session = securities_bank();
    let challenge = tan_challenge(session.execute(
        SecuritiesOrder::new(depot(&session), MT502.to_vec()),
        vector!("business/securities-confirm/02-order.request.fints"),
        vector!("business/securities-confirm/02-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/securities-confirm/03-tan.request.fints"),
        vector!("business/securities-confirm/03-tan.response.fints"),
    );
    let held = session.accepted(progress).into_value();
    assert!(held.confirmation_required());
    let confirmation = SecuritiesOrder::new(depot(&session), MT502.to_vec()).confirming(&held);
    let challenge = tan_challenge(session.execute(
        confirmation,
        vector!("business/securities-confirm/04-confirm.request.fints"),
        vector!("business/securities-confirm/04-confirm.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/securities-confirm/05-tan.request.fints"),
        vector!("business/securities-confirm/05-tan.response.fints"),
    );
    assert!(!session.accepted(progress).value().confirmation_required());
}

#[test]
fn hkwso_lists_the_orders_of_the_depot() {
    // [Messages C.4.2.2.3] one HIWSO per order; an order known by its
    // number only.
    let mut session = securities_bank();
    let progress = session.execute(
        SecuritiesOrders::of(depot(&session)),
        vector!("business/securities-status/02-status.request.fints"),
        vector!("business/securities-status/02-status.response.fints"),
    );
    let orders = session.accepted(progress).into_value();
    assert_eq!(orders.len(), 2);
    let open = &orders[0];
    assert_eq!((open.status(), open.is_changeable(), open.is_split()), (SecuritiesOrderStatus::Accepted, true, false));
    assert_eq!(
        (open.order().order_id().map(OrderId::as_str), open.order().order_number().map(OrderNumber::as_str)),
        (Some("WPO-0001"), Some("4711"))
    );
    assert_eq!(open.recorded(), Some((date(2026, 12, 4), Some(time(12, 0, 0)))));
    assert_eq!(open.valid_until(), Some((date(2026, 12, 31), None)));
    assert_eq!(open.depot().number(), Some("9900000001"));
    let settled = &orders[1];
    assert_eq!(
        (settled.status(), settled.order().order_id().map(OrderId::as_str)),
        (SecuritiesOrderStatus::Settled, None)
    );
    assert_eq!(settled.order().order_number().map(OrderNumber::as_str), Some("4690"));
}

#[test]
fn hkwps_cancels_an_order_with_a_tan() {
    // [Messages C.4.1.4] HKWPS with the depot ("Depot erforderlich" J) and
    // the Auftragsidentifikation; 0020 "Auftrag gestrichen", HIWPS status 5.
    let mut session = securities_bank();
    let order = SecuritiesOrderRef::by_id(OrderId::new("WPO-0001").unwrap());
    let challenge = tan_challenge(session.execute(
        CancelSecuritiesOrder::new(depot(&session), order),
        vector!("business/securities-cancel/02-order.request.fints"),
        vector!("business/securities-cancel/02-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/securities-cancel/03-tan.request.fints"),
        vector!("business/securities-cancel/03-tan.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    assert_eq!(reply.value().status(), Some(SecuritiesOrderStatus::CancellationRecorded));
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("WPO-0001"));
}
