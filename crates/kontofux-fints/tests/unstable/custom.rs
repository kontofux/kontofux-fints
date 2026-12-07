//! The open door for transactions the library has no operation for:
//! `op::Custom` sends any request segment through the full dialog, security
//! and authentication machinery and returns the bank's response segments as
//! received (ARCHITECTURE §9.1).
//!
//! The test request is `HKSAL` 7 [Messages C.2.1.2.2], which the mock bank
//! answers; for the engine it is an arbitrary segment.

use kontofux_fints::Error;
use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::op::{Custom, OperationKind};
use kontofux_fints::outcome::OrderStage;
use kontofux_fints::sca::Challenge;
use kontofux_fints::state::StateError;
use kontofux_fints::transport::Delivery;
use kontofux_fints::types::Bic;
use kontofux_fints::v3::segment::Segment;
use kontofux_fints::v3::segment::business::balance::{HisalV7, HksalV7, HksalV8};
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints_testkit::bank::{At, Fault, MockBalance, MockBank, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::support::flow::{self, done, session, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_custom_request_returns_the_banks_response_segments_as_received,
    a_custom_request_is_authorised_like_a_typed_one,
    a_lost_answer_to_a_custom_request_leaves_it_in_doubt,
);

fn request() -> Custom<HksalV7> {
    // With an IBAN, `kti` needs the BIC as well [Messages B.3.2].
    let bic = Some(Bic::parse("TESTDEFFXXX").unwrap());
    let account = Kti { iban: Some(fixtures::iban(fixtures::IBAN)), bic, number: None, subaccount: None, bank: None };
    Custom::new(HksalV7 { account, all_accounts: false, max_entries: None, touchdown: None })
}

fn with_balance() -> Scenario {
    Scenario::new().balance(MockBalance::new(
        fixtures::iban(fixtures::IBAN),
        fixtures::euros(4_200),
        fixtures::date(3, 4),
    ))
}

fn a_custom_request_returns_the_banks_response_segments_as_received<F: Flavour>() {
    let (_bank, mut access) = session::<F>(with_balance());

    let reply = done(access.execute(&fixtures::credentials(), request()));

    // Only the business answer: the return codes are the reply's feedback.
    let heads: Vec<_> =
        reply.value().segments().iter().map(|segment| (segment.head().id, segment.head().version)).collect();
    assert_eq!(heads, [(HisalV7::ID, 7)]);
    assert!(reply.value().segments()[0].as_bytes().starts_with(b"HISAL:"));
    assert!(reply.feedback().contains(ReturnCode::new(20).unwrap()), "{:?}", reply.feedback());
}

fn a_custom_request_is_authorised_like_a_typed_one<F: Flavour>() {
    let scenario = with_balance().sca(Transaction::Balance, Sca::Required);
    let (_bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let challenge = tan(access.execute(&credentials, request()));

    // The persisted challenge knows its request segment and version.
    let bytes = Challenge::Tan(challenge).to_bytes();
    assert_eq!(Challenge::<Custom<HksalV8>>::from_bytes(&bytes).unwrap_err(), StateError::WrongKind);
    let Challenge::Tan(challenge) = Challenge::<Custom<HksalV7>>::from_bytes(&bytes).unwrap() else {
        panic!("a TAN challenge")
    };
    let reply = done(access.resume(&credentials, challenge.answer(fixtures::tan())));
    let ids: Vec<_> = reply.value().segments().iter().map(|segment| segment.head().id).collect();
    assert_eq!(ids, [HisalV7::ID], "the answer refers to the HKTAN; HITAN is the engine's");
}

fn a_lost_answer_to_a_custom_request_leaves_it_in_doubt<F: Flavour>() {
    // The engine cannot know what an unknown segment does: it treats it as
    // an order (ARCHITECTURE §9.1, §11.1).
    let scenario =
        with_balance().fault(At::Transaction(Transaction::Balance), Fault::ConnectionLost(Delivery::Unknown));
    let bank = MockBank::new(scenario);
    let mut access = F::load(bank.setup(), &bank, MemoryStore::new()).unwrap();
    flow::set_up(&mut access);
    flow::login(&mut access);

    let error = access.execute(&fixtures::credentials(), request()).unwrap_err();

    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
    let order = access.orders_in_doubt()[0].order();
    assert_eq!((order.kind(), order.stage()), (OperationKind::Custom, OrderStage::Submission));
}
