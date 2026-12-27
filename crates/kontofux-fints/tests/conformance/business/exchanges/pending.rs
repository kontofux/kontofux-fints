//! The bank's own list of transactions not booked yet [Messages
//! C.2.1.1.5], in two pages [Formals B.6.3]. The bank is the one of
//! BPD 22 (`business/pending-bank/`), which adds HIVMKS and exempts HKVMK
//! from a TAN (HIPINS `HKVMK:N`): the requests go out without HKTAN.

use kontofux_fints::dialog::{Authenticated, Dialog};
use kontofux_fints::op::{Collector, Paged, PayloadFormat, PendingTransactions};
use kontofux_fints::state::{AccessState, Availability, Service, TanNeed};
use kontofux_fints::types::TanMethodId;

use super::{Session, account, fetch_bpd, synchronize};
use crate::business::values::touchdown;
use crate::dialogs::{built, codes, done, exchange};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};

/// Logged in at the bank of BPD 22, whose UPD permit HKVMK.
fn pending_bank() -> Session {
    let mut state = AccessState::new();
    fetch_bpd(&mut state, vector!("business/pending-bank/01-bpd.response.fints"));
    synchronize(&mut state, vector!("business/pending-bank/02-sync.request.fints"));
    state.select_tan_method(TanMethodId::new(912).unwrap()).unwrap();
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), &state, &credentials(), &mut env(&mut entropy)));
    let opened = done(exchange(
        transmit,
        vector!("business/pending-bank/03-login.request.fints"),
        vector!("business/pending-bank/03-login.response.fints"),
        &mut state,
        &mut entropy,
    ));
    Session { state, dialog: Some(opened.dialog), entropy }
}

#[test]
fn hkvmk_follows_the_touchdown_to_the_second_page() {
    // [Messages C.2.1.1.5] the account as `ktv` from the UPD, "Alle Konten"
    // N; [Formals B.6.3] the same request with the touchdown point of the
    // 3040; the MT942 is cut inside a field and whole again when joined.
    let mut session = pending_bank();
    let account_known = session.state.user().unwrap().accounts()[0].clone();
    assert_eq!(
        session.state.capabilities().service(Service::PendingTransactions, Some(&account_known)),
        Availability::Offered { tan: TanNeed::NotRequired }
    );
    let request = PendingTransactions::of(account()).without_tan();
    let first = session.execute(
        request.clone(),
        vector!("business/pending/02-page.request.fints"),
        vector!("business/pending/02-page.response.fints"),
    );
    let first = session.accepted(first);
    assert_eq!(codes(first.feedback()), [10, 3040]);
    let point = first.touchdown().cloned().expect("a touchdown");
    assert_eq!(point, touchdown("VMK-PAGE-2"));
    let second = session.execute(
        request.continue_from(point),
        vector!("business/pending/03-page.request.fints"),
        vector!("business/pending/03-page.response.fints"),
    );
    let second = session.accepted(second);
    assert_eq!((codes(second.feedback()), second.touchdown()), (vec![10, 20], None));

    let mut document = Collector::new(1 << 10);
    for page in [first.into_value(), second.into_value()] {
        document.push(page.pending.expect("a fragment")).unwrap();
    }
    let document = document.finish().unwrap();
    assert_eq!(document.format(), &PayloadFormat::Mt942);
    assert!(document.bytes().starts_with(b"\r\n:20:STARTDISPE\r\n") && document.bytes().ends_with(b"\r\n-"));
    assert!(document.bytes().windows(24).any(|text| text == b":86:106?00KARTENZAHLUNG?"));
}
