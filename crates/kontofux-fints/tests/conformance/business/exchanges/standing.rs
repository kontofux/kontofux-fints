//! Standing orders [Messages C.10.2.3]: create with a TAN (HKCDE, HICDE with
//! the order id), list without one (HKCDB, HIPINS `HKCDB:N`) and delete the
//! listed order with a TAN (HKCDL repeats the order as the bank listed it).

use kontofux_fints::op::{
    CreateStandingOrder, DeleteStandingOrder, ScheduleUnit, StandingOrderSchedule, StandingOrders,
};
use kontofux_fints::types::OrderId;
use kontofux_fints::types::VirtualDate;

use super::{DOCUMENT, account, document, plain_bank, tan_challenge};
use crate::business::values::date;
use crate::dialogs::codes;

#[test]
fn hkcde_creates_a_monthly_standing_order() {
    // [Messages C.10.2.3.1] HKCDE: `kti`, descriptor, pain.001 and the
    // Dauerauftragsdetails (first execution 2027-01-01, Zeiteinheit M, Turnus
    // 1, Ausführungstag 1) [D]; HICDE returns the Auftragsidentifikation.
    let schedule = StandingOrderSchedule::monthly(date(2027, 1, 1), 1, 1).unwrap();
    let mut session = plain_bank();
    let challenge = tan_challenge(session.execute(
        CreateStandingOrder::new(account(), document(), schedule),
        vector!("business/standing-create/02-order.request.fints"),
        vector!("business/standing-create/02-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/standing-create/03-tan.request.fints"),
        vector!("business/standing-create/03-tan.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    assert_eq!(reply.value().order_id().map(OrderId::as_str), Some("STO-0001"));
}

#[test]
fn hkcdb_lists_and_hkcdl_deletes_the_listed_order() {
    // [Messages C.10.2.3.4] HKCDB names the pain.001 schema of HISPAS; HICDB
    // returns the order with its id and details. [C.10.2.3.6] HKCDL sends
    // the order as listed, without "Ausführungsdatum" (delete at once).
    let mut session = plain_bank();
    let listed = session.execute(
        StandingOrders::of(account()),
        vector!("business/standing-delete/02-list.request.fints"),
        vector!("business/standing-delete/02-list.response.fints"),
    );
    let listed = session.accepted(listed);
    assert_eq!(listed.touchdown(), None);
    let [order] = listed.value().as_slice() else { panic!("expected one order, got {}", listed.value().len()) };
    assert_eq!(order.order_id().map(OrderId::as_str), Some("STO-0001"));
    assert_eq!(order.document().unwrap().bytes(), DOCUMENT);
    let schedule = order.schedule();
    assert_eq!(
        (schedule.first(), schedule.unit(), schedule.every(), schedule.day()),
        (VirtualDate::new(2026, 2, 1).unwrap(), ScheduleUnit::Monthly, 1, 1)
    );
    assert_eq!(schedule.last(), None);

    let challenge = tan_challenge(session.execute(
        DeleteStandingOrder::new(order),
        vector!("business/standing-delete/03-order.request.fints"),
        vector!("business/standing-delete/03-order.response.fints"),
    ));
    let progress = session.answer(
        challenge,
        vector!("business/standing-delete/04-tan.request.fints"),
        vector!("business/standing-delete/04-tan.response.fints"),
    );
    assert_eq!(codes(session.accepted(progress).feedback()), [10, 20]);
}
