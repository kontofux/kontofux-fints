//! Amount integrity from end to end: what the application enters is what
//! the bank receives, to the cent, and what the bank reports is what the
//! application reads.
//!
//! - Sent: amounts in pain.001 have two fraction digits and a point
//!   ([DK 2.3.3] `ActiveOrHistoricCurrencyAndAmount_SCT_SCTinst`: 0.01 to
//!   999999999.99, "a period is used as decimal separator"); `CtrlSum` is
//!   the total of all individual amounts ([DK 2.2.1]; XSD `DecimalNumber`,
//!   at most 18 digits). Each row goes through the facade (transfer,
//!   instant payment, scheduled transfer) or, for a batch, the protocol
//!   library's `BatchTransfer`, through the mock bank, and is read back
//!   from the document the bank executed (its ledger).
//! - Refused: an amount outside the scheme stops the call before anything
//!   is sent (the bank received no further message); so does a stated
//!   batch sum that `wrt` cannot carry.
//! - Received: `wrt` is a float with a comma, trailing fraction zeros cut
//!   ([Formals B.4.1] "float", [B.4.2] "wrt float ..15"); balances (`HISAL`
//!   `sdo`/`btg`, [Messages C.2.1.2]) and the amount of a suspended
//!   standing order (`HICDB` "Aussetzung", [Messages C.10.2.3.4]) arrive as
//!   the same value however many places the bank was given.
//!
//! Standing orders are created from documents of the same pain.001 writer,
//! and the coming pain.008 writer uses the same amount and sum rules
//! (`kontofux-fints-formats`, crate-private `pain::rules`); their written
//! amounts are therefore covered by the transfer rows and by the formats
//! crate's conformance tests.

use kontofux_fints::blocking::Access;
use kontofux_fints::op::{BatchTransfer, Operation, StandingOrders};
use kontofux_fints::sca::Step as CoreStep;
use kontofux_fints::types::{Amount, Currency, Decimal as CoreDecimal};
use kontofux_fints_banking::{Account, Error, Speed, Transfer};
use kontofux_fints_formats::pain001::{self, Account as PainAccount, Created, CreditTransfer, Initiation};
use kontofux_fints_formats::{Date as FormatsDate, Decimal, Iban as FormatsIban, WriteError, bridge};
use kontofux_fints_testkit::bank::{MockBalance, MockBank, MockStandingOrder, MockSuspension, Scenario};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, answer, finish, logged_in, messages};
use crate::support::{Facade, Flavour, prepared};

both_facades!(
    entered_amounts_reach_the_bank_exactly,
    amounts_outside_the_scheme_are_refused_before_anything_is_sent,
    balances_are_read_exactly_however_the_bank_was_given_them,
);

/// How the application submits a transfer through the facade.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Transfer,
    Instant,
    Scheduled,
}

const KINDS: [Kind; 3] = [Kind::Transfer, Kind::Instant, Kind::Scheduled];

/// Amounts as an application enters them, with the text pain.001 must
/// carry for each.
fn entered() -> Vec<(Decimal, &'static str)> {
    vec![
        (Decimal::new(1, 2).unwrap(), "0.01"),
        (Decimal::new(10, 2).unwrap(), "0.10"),
        (Decimal::new(1, 1).unwrap(), "0.10"),
        (Decimal::new(100, 2).unwrap(), "1.00"),
        (Decimal::new(1, 0).unwrap(), "1.00"),
        (Decimal::new(125, 1).unwrap(), "12.50"),
        (Decimal::new(12_500, 3).unwrap(), "12.50"),
        (Decimal::new(99_999_999_999, 2).unwrap(), "999999999.99"),
    ]
}

/// Amounts the scheme does not allow ([DK 2.3.3]).
fn refused() -> Vec<Decimal> {
    vec![
        Decimal::ZERO,
        Decimal::new(-1, 2).unwrap(),
        Decimal::new(-100, 2).unwrap(),
        Decimal::new(1, 3).unwrap(),
        Decimal::new(12_505, 3).unwrap(),
        Decimal::new(100_000_000_000, 2).unwrap(),
        Decimal::new(i64::MAX, 2).unwrap(),
    ]
}

fn transfer(amount: Decimal) -> Transfer {
    let amount = Amount { value: amount, currency: Currency::EUR };
    Transfer::new(fixtures::PAYEE, fixtures::iban(fixtures::PAYEE_IBAN), amount).purpose("Betrag")
}

fn submit<B: Facade>(bank: &mut B, account: &Account, kind: Kind, amount: Decimal) -> Result<(), Error> {
    let credentials = fixtures::credentials();
    match kind {
        Kind::Transfer | Kind::Instant => {
            let speed = if matches!(kind, Kind::Instant) { Speed::Instant } else { Speed::Standard };
            let order = bank.prepare_transfer(account, &transfer(amount), speed)?;
            let step = bank.submit(&credentials, order)?;
            finish(bank, step).map(drop)
        }
        Kind::Scheduled => {
            let order = bank.prepare_scheduled_transfer(account, &transfer(amount), fixtures::date(2, 1))?;
            let step = bank.submit(&credentials, order)?;
            finish(bank, step).map(drop)
        }
    }
}

/// The texts of every element `name` in `xml`, in document order.
fn values<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    xml.split(open.as_str())
        .skip(1)
        .filter_map(|rest| rest.split_once('>').and_then(|(_, rest)| rest.split_once('<')).map(|(text, _)| text))
        .collect()
}

/// The document of the last order the bank executed, as text.
fn last_document(mock: &MockBank) -> String {
    let ledger = mock.ledger();
    let order = ledger.executed().last().expect("an executed order");
    String::from_utf8(order.document().to_vec()).unwrap()
}

fn entered_amounts_reach_the_bank_exactly<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    for kind in KINDS {
        for (amount, expected) in entered() {
            submit(&mut bank, &account, kind, amount).unwrap_or_else(|error| panic!("{kind:?} {amount}: {error:?}"));

            let xml = last_document(&mock);
            assert_eq!(values(&xml, "InstdAmt"), [expected], "{kind:?} {amount}");
            assert_eq!(values(&xml, "CtrlSum"), [expected, expected], "{kind:?} {amount}: group and payment");
        }
    }
    assert_eq!(mock.ledger().executed().len(), KINDS.len() * entered().len());
}

fn amounts_outside_the_scheme_are_refused_before_anything_is_sent<F: Flavour>() {
    let (mock, mut bank) = logged_in::<F>(Scenario::new());
    let account = flow::first_account(&mut bank);
    let sent = messages(&mock);
    for kind in KINDS {
        for amount in refused() {
            let result = submit(&mut bank, &account, kind, amount);

            assert!(matches!(result, Err(Error::Document(WriteError::Amount))), "{kind:?} {amount}: {result:?}");
            assert_eq!(messages(&mock), sent, "{kind:?} {amount}: nothing sent");
        }
    }
    assert!(mock.ledger().executed().is_empty());
}

/// Amounts as a bank may have been given them, with the value in cents the
/// application must read.
fn reported() -> Vec<(Amount, i64)> {
    let euro = |mantissa, scale| Amount { value: CoreDecimal::new(mantissa, scale).unwrap(), currency: Currency::EUR };
    vec![
        (euro(0, 0), 0),
        (euro(1, 2), 1),
        (euro(1, 1), 10),
        (euro(10, 2), 10),
        (euro(1, 0), 100),
        (euro(100, 2), 100),
        (euro(125, 1), 1_250),
        (euro(12_500, 3), 1_250),
        (euro(99_999_999_999, 2), 99_999_999_999),
        // "999999999999,99": the longest `wrt` there is [Formals B.4.2].
        (euro(99_999_999_999_999, 2), 99_999_999_999_999),
        (euro(-1_250, 2), -1_250),
        (euro(-1, 2), -1),
    ]
}

fn balances_are_read_exactly_however_the_bank_was_given_them<F: Flavour>() {
    for (given, cents) in reported() {
        // `btg` carries no sign [Messages B.3.2]: the available amount is
        // given unsigned.
        let unsigned = CoreDecimal::new(given.value.mantissa().abs(), given.value.scale()).unwrap();
        let available = Amount { value: unsigned, currency: given.currency };
        let balance =
            MockBalance::new(fixtures::iban(fixtures::IBAN), given, fixtures::date(1, 2)).available(available);
        let (_mock, mut bank) = logged_in::<F>(Scenario::new().balance(balance));
        let account = flow::first_account(&mut bank);

        let balances = flow::done(bank.balance(&fixtures::credentials(), &account)).into_value();

        assert_eq!(balances.booked().amount(), fixtures::euros(cents), "booked {}", given.value);
        assert_eq!(balances.available(), Some(fixtures::euros(cents.abs())), "available {}", given.value);
    }
}

/// An access of the protocol library to `mock`, set up and logged in: what
/// an application uses for what the facade does not offer (batches,
/// standing orders).
fn core_session(mock: &MockBank) -> Access<MockBank> {
    let credentials = fixtures::credentials();
    let mut access = Access::builder(mock.setup(), mock.clone())
        .state(prepared(mock))
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .build();
    let mut step = access.open(&credentials).expect("login");
    loop {
        match step {
            CoreStep::Done(_) => return access,
            CoreStep::Challenge(challenge) => {
                step = access.resume(&credentials, answer(challenge)).expect("login with a challenge");
            }
        }
    }
}

/// Runs `op` in the open dialog, answering every challenge.
fn run<O: Operation>(access: &mut Access<MockBank>, op: O) -> O::Output {
    let credentials = fixtures::credentials();
    let mut step = access.execute(&credentials, op).expect("the request");
    loop {
        match step {
            CoreStep::Done(reply) => return reply.into_value(),
            CoreStep::Challenge(challenge) => {
                step = access.resume(&credentials, answer(challenge)).expect("the answer");
            }
        }
    }
}

/// A pain.001 batch of `amounts` from the test user's account, in the
/// schema the mock bank accepts.
fn batch_document(amounts: &[Decimal]) -> Result<kontofux_fints::op::SepaDocument, WriteError> {
    let descriptors = [fixtures::pain_001()];
    let (schema, descriptor) = bridge::choose_pain001(&descriptors).expect("a schema");
    let debtor = PainAccount::new(fixtures::HOLDER, FormatsIban::parse(fixtures::IBAN).unwrap());
    let created = Created { date: FormatsDate::new(2026, 1, 15).unwrap(), hour: 12, minute: 0, second: 0 };
    let mut initiation = Initiation::new("BATCH-1", created, debtor);
    for amount in amounts {
        let creditor = PainAccount::new(fixtures::PAYEE, FormatsIban::parse(fixtures::PAYEE_IBAN).unwrap());
        initiation = initiation.with_transfer(CreditTransfer::new(creditor, *amount));
    }
    let document = pain001::write(&initiation, schema)?;
    Ok(bridge::sepa_document(document, descriptor).expect("the descriptor of the schema"))
}

#[test]
fn a_batch_reaches_the_bank_with_every_amount_and_their_sum() {
    let mock = MockBank::new(Scenario::new());
    let mut access = core_session(&mock);
    let amounts: Vec<Decimal> = entered().into_iter().map(|(amount, _)| amount).collect();
    let document = batch_document(&amounts).unwrap();

    run(&mut access, BatchTransfer::new(fixtures::account(), document).single_bookings());

    let xml = last_document(&mock);
    let expected: Vec<&str> = entered().into_iter().map(|(_, text)| text).collect();
    assert_eq!(values(&xml, "InstdAmt"), expected);
    // 0.01 + 0.10 + 0.10 + 1.00 + 1.00 + 12.50 + 12.50 + 999999999.99
    assert_eq!(values(&xml, "CtrlSum"), ["1000000027.20", "1000000027.20"]);
    assert_eq!(values(&xml, "NbOfTxs"), ["8", "8"]);
}

#[test]
fn a_batch_with_one_amount_outside_the_scheme_is_never_written() {
    // [DK 2.3.3] each amount on its own; the batch is refused as a whole,
    // so there is no document that could be sent.
    for amount in refused() {
        let result = batch_document(&[Decimal::new(1_250, 2).unwrap(), amount]);
        assert!(matches!(result, Err(WriteError::Amount)), "{amount}: {result:?}");
    }
}

#[test]
fn a_suspended_standing_order_s_amount_is_read_exactly() {
    for (given, cents) in reported().into_iter().filter(|(given, _)| !given.value.is_negative()) {
        let suspension = MockSuspension::between(fixtures::date(7, 1), fixtures::date(9, 1)).with_amount(given);
        let schedule = kontofux_fints::op::StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();
        let order = MockStandingOrder::new(
            fixtures::iban(fixtures::IBAN),
            "SO-1",
            fixtures::transfer_document(80_000, "RENT"),
            schedule,
        )
        .suspended(suspension);
        let mock = MockBank::new(Scenario::new().standing_order(order));
        let mut access = core_session(&mock);

        let orders = run(&mut access, StandingOrders::of(fixtures::account()));

        let suspension = orders[0].suspension().expect("the suspension");
        assert_eq!(suspension.amount(), Some(fixtures::euros(cents)), "{}", given.value);
    }
}

#[test]
fn a_batch_sum_that_wrt_cannot_carry_is_refused_before_sending() {
    // HKCCM "Summenfeld" `btg` [Messages C.10.3.1.1]: `wrt` has no sign and
    // at most 15 characters [Formals B.4.1, B.4.2].
    let mock = MockBank::new(Scenario::new());
    let mut access = core_session(&mock);
    let euro = |mantissa, scale| Amount { value: CoreDecimal::new(mantissa, scale).unwrap(), currency: Currency::EUR };
    for total in [euro(-1_250, 2), euro(1_000_000_000_000_001, 2)] {
        let document = batch_document(&[Decimal::new(1_250, 2).unwrap()]).unwrap();
        let sent = messages(&mock);

        let result =
            access.execute(&fixtures::credentials(), BatchTransfer::new(fixtures::account(), document).total(total));

        assert!(matches!(result, Err(kontofux_fints::Error::Invalid(_))), "{}: {result:?}", total.value);
        assert_eq!(messages(&mock), sent, "{}: nothing sent", total.value);
    }
}

#[test]
fn a_batch_total_that_differs_from_the_written_document_is_refused_before_sending() {
    // The "Summenfeld" checks the document [Messages C.10.3.1.1]; the
    // document's `CtrlSum` is the sum of its `InstdAmt` [DK Anlage 3 2.2.1].
    let mock = MockBank::new(Scenario::new());
    let mut access = core_session(&mock);
    let euro = |cents| Amount { value: CoreDecimal::new(cents, 2).unwrap(), currency: Currency::EUR };
    let document = batch_document(&[Decimal::new(1_250, 2).unwrap(), Decimal::new(100, 2).unwrap()]).unwrap();
    assert_eq!(document.control_sum(), Some(euro(1_350)), "the bridge carries the document's sum");
    let sent = messages(&mock);

    let batch = BatchTransfer::new(fixtures::account(), document).total(euro(1_300));
    let result = access.execute(&fixtures::credentials(), batch);

    let expected = kontofux_fints::error::EncodeError::Inconsistent { field: "total" };
    assert!(matches!(&result, Err(kontofux_fints::Error::Invalid(found)) if *found == expected), "{result:?}");
    assert_eq!(messages(&mock), sent, "nothing sent");
}
