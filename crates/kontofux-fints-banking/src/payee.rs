//! The result of a Verification of Payee where the bank gives it only in a
//! payment status report: Atruvia and Commerzbank report
//! only in the pain.002 (`TxInfAndSts/TxSts`, the name on record of a close
//! match in `AddtlInf`), Sparkassen inline; for batches every bank uses the
//! report (behaviour reported by python-fints #220, #223, phpFinTS
//! `VopHelper`; reference only).
//!
//! The worst result wins, so that a match never hides a mismatch: a
//! transaction the report does not list has the status of its block or of
//! the document [DK 26.11 2.2.6.5].

use kontofux_fints::sca::{PayeeCheck, PayeeStatus};
use kontofux_fints_formats::Limits;
use kontofux_fints_formats::pain002::{self, Status, StatusReport, TransactionStatus};

use crate::error::Error;

/// The Verification of Payee of an order, with the result per transaction
/// where the bank reported one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayeeReport {
    overall: PayeeStatus,
    transactions: Vec<PayeeResult>,
}

/// The result for one transaction of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayeeResult {
    end_to_end_id: Option<String>,
    status: PayeeStatus,
}

impl PayeeResult {
    /// The transaction's end-to-end identification, as the report names it.
    pub fn end_to_end_id(&self) -> Option<&str> {
        self.end_to_end_id.as_deref()
    }

    /// Its result: a close match carries the name the payee's bank has on
    /// record, not applicable the bank's reason.
    pub fn status(&self) -> &PayeeStatus {
        &self.status
    }
}

impl PayeeReport {
    /// The result of `check`: the one it states, or, where it says
    /// [`PayeeStatus::SeeReport`], the worst result of its status report,
    /// read within `limits`. Without a report, or with one that names no
    /// result, the status stays `SeeReport`: show the bank's notice and let
    /// the user decide.
    ///
    /// # Errors
    ///
    /// [`Error::Statement`] when the report cannot be read.
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, PayeeOutcome, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Challenge, Iban, PayeeReport, Speed, Step, Transfer};
    /// use kontofux_fints_banking::statement::Limits;
    /// # let close = PayeeOutcome::CloseMatch { actual_name: "Erika Musterfrau".to_owned() };
    /// # let mock = MockBank::new(Scenario::new().payee_check(close).payee_report_only(true));
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # let _ = bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # let _ = bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// # let transfer = Transfer::new("Erika Mustermann", Iban::parse("DE02120300000000202051")?, Amount::eur("5")?);
    /// # let order = bank.prepare_transfer(&account, &transfer, Speed::Standard)?;
    /// if let Step::Challenge(Challenge::Payee(check)) = bank.submit(&credentials, order)? {
    ///     let report = PayeeReport::read(check.check(), &Limits::default())?;
    ///     println!("{:?}", report.status()); // a close match, with the name on record
    ///     # let _ = bank.resume(&credentials, check.cancel());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn read(check: &PayeeCheck, limits: &Limits) -> Result<Self, Error> {
        let report = match (check.status(), check.report()) {
            (PayeeStatus::SeeReport, Some(report)) => pain002::read(report.bytes(), limits)?.value,
            (status, _) => return Ok(Self { overall: status.clone(), transactions: Vec::new() }),
        };
        let transactions: Vec<PayeeResult> = report.transactions().iter().filter_map(result).collect();
        let overall = worst(&report, &transactions).unwrap_or(PayeeStatus::SeeReport);
        Ok(Self { overall, transactions })
    }

    /// The result of the order as a whole: the worst of all.
    pub fn status(&self) -> &PayeeStatus {
        &self.overall
    }

    /// The results the report lists per transaction, in its order.
    pub fn transactions(&self) -> &[PayeeResult] {
        &self.transactions
    }
}

/// The result of one listed transaction, if its status is one of the
/// Verification of Payee.
fn result(transaction: &TransactionStatus) -> Option<PayeeResult> {
    let status = match transaction.status() {
        Status::PayeeMatch => PayeeStatus::Match,
        Status::PayeeCloseMatch => {
            PayeeStatus::CloseMatch { actual_name: transaction.verified_name().map(str::to_owned) }
        }
        Status::PayeeNoMatch => PayeeStatus::NoMatch,
        Status::PayeeNotApplicable => {
            let reason = transaction.additional_information().join(" ");
            PayeeStatus::NotApplicable { reason: (!reason.is_empty()).then_some(reason) }
        }
        _ => return None,
    };
    Some(PayeeResult { end_to_end_id: transaction.end_to_end_id().map(str::to_owned), status })
}

/// How bad a result is for the user: higher is worse.
fn severity(status: &PayeeStatus) -> u8 {
    match status {
        PayeeStatus::Match => 0,
        PayeeStatus::NoDeviationReported { .. } => 1,
        PayeeStatus::CloseMatch { .. } => 2,
        PayeeStatus::NotApplicable { .. } => 3,
        PayeeStatus::NoMatch => 4,
        _ => 0,
    }
}

/// The worst result among the transactions and the statuses of the blocks
/// and of the document (`RVCM`, "completed with mismatches", is at least a
/// close match).
fn worst(report: &StatusReport, transactions: &[PayeeResult]) -> Option<PayeeStatus> {
    let summary =
        report.group_status().into_iter().chain(report.payment_information().iter().filter_map(|block| block.status()));
    let summarised = summary.filter_map(|status| match status {
        Status::PayeeMatch => Some(PayeeStatus::Match),
        Status::PayeeVerifiedWithMismatches | Status::PayeeCloseMatch => {
            Some(PayeeStatus::CloseMatch { actual_name: None })
        }
        Status::PayeeNoMatch => Some(PayeeStatus::NoMatch),
        Status::PayeeNotApplicable => Some(PayeeStatus::NotApplicable { reason: None }),
        _ => None,
    });
    let listed = transactions.iter().map(|result| result.status.clone());
    // Listed results first: of two equally bad, the one with details wins.
    listed.chain(summarised).fold(None, |worst: Option<PayeeStatus>, status| match worst {
        Some(worst) if severity(&worst) >= severity(&status) => Some(worst),
        _ => Some(status),
    })
}
