//! The pending direct debits and batches limited to a period of collection
//! dates ("Von Datum", "Bis Datum" of `HKDBS`, `HKDMB` and their B2B
//! twins), which a request may carry only where the bank's parameters say
//! "Zeitraum möglich" [Messages D].

use kontofux_fints::Error;
use kontofux_fints::error::NotOffered;
use kontofux_fints::op::{DebitBatches, ScheduledDebits};
use kontofux_fints_testkit::bank::{MockDebitBatch, Scenario};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, session};
use crate::support::{Driver, Flavour};

both_drivers!(
    the_batches_are_listed_within_the_period_where_the_bank_allows_one,
    the_period_of_single_debits_is_sent_where_the_bank_allows_one,
    a_period_the_bank_does_not_allow_is_refused_before_sending,
);

fn bank(period_allowed: bool) -> Scenario {
    let batch = |id, day| {
        let iban = fixtures::iban(fixtures::IBAN);
        MockDebitBatch::new(iban, id, fixtures::date(1, 2), fixtures::date(1, day), 2, fixtures::euros(7_200))
    };
    Scenario::new()
        .sepa_descriptors(vec![fixtures::pain_001(), fixtures::pain_008(), fixtures::camt_052()])
        .debit_list_period(period_allowed)
        .pending_debit_batch(batch("EARLY", 9))
        .pending_debit_batch(batch("LATE", 20))
}

fn the_batches_are_listed_within_the_period_where_the_bank_allows_one<F: Flavour>() {
    let (mock, mut access) = session::<F>(bank(true));
    let request = DebitBatches::of(fixtures::account()).since(fixtures::date(1, 10)).until(fixtures::date(1, 31));

    let batches = done(access.execute(&fixtures::credentials(), request)).into_value();

    let ids: Vec<_> = batches.iter().map(|batch| batch.order_id().as_str().to_owned()).collect();
    assert_eq!(ids, ["LATE"]);
    let sent = String::from_utf8_lossy(mock.ledger().sent("HKDMB")[0]).into_owned();
    assert!(sent.contains(&format!("+{}+{}", dat(1, 10), dat(1, 31))), "Von Datum, Bis Datum: {sent}");
}

fn the_period_of_single_debits_is_sent_where_the_bank_allows_one<F: Flavour>() {
    let (mock, mut access) = session::<F>(bank(true));
    let request = ScheduledDebits::of(fixtures::account()).since(fixtures::date(1, 10));
    assert_eq!(request.period(), (Some(fixtures::date(1, 10)), None));

    done(access.execute(&fixtures::credentials(), request));

    let sent = String::from_utf8_lossy(mock.ledger().sent("HKDBS")[0]).into_owned();
    assert!(sent.contains(&format!("+{}'", dat(1, 10))) || sent.contains(&format!("+{}+", dat(1, 10))), "{sent}");
}

fn a_period_the_bank_does_not_allow_is_refused_before_sending<F: Flavour>() {
    let (mock, mut access) = session::<F>(bank(false));
    let sent = flow::messages(&mock);

    let error = access
        .execute(&fixtures::credentials(), DebitBatches::of(fixtures::account()).since(fixtures::date(1, 10)))
        .unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { what: "a period", .. })), "{error:?}");
    assert_eq!(flow::messages(&mock), sent, "nothing was sent");
}

/// A date of the fixtures' year as FinTS writes it (`dat`, `JJJJMMTT`).
fn dat(month: u8, day: u8) -> String {
    let date = fixtures::date(month, day);
    format!("{:04}{:02}{:02}", date.year(), date.month(), date.day())
}
