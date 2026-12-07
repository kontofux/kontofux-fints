//! Empfangsquittung (`HKQTG`) [Messages C.9.4] for fetched electronic
//! statements.

use super::{ElectronicStatement, StatementReceipt};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::sealed;
use crate::v3::segment::EncodeError;
use crate::v3::segment::Segment;
use crate::v3::segment::business::electronic::receipt::HkqtgV1;
use crate::v3::segment::element::Bytes;

/// Acknowledges the receipt of statements (`HKQTG`, one per receipt, in
/// one message).
///
/// "Die Quittung bezieht sich immer auf die unmittelbar vorangegangene
/// Kreditinstitutsantwortnachricht innerhalb eines Dialoges" [Messages
/// C.9.4]: execute it in the dialog that delivered the statements, as the
/// very next request. A receipt of another dialog or of an earlier answer
/// is refused before anything is sent
/// ([`NotOffered::NotAllowed`](crate::error::NotOffered::NotAllowed)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcknowledgeStatements {
    receipts: Vec<StatementReceipt>,
}

impl AcknowledgeStatements {
    /// Acknowledges these receipts.
    pub fn new(receipts: impl IntoIterator<Item = StatementReceipt>) -> Self {
        Self { receipts: receipts.into_iter().collect() }
    }

    /// Acknowledges every statement of `statements` that needs it; `None`
    /// if none does.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints::sca::Step;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// use kontofux_fints::op::{AcknowledgeStatements, ElectronicStatements};
    ///
    /// let Step::Done(listed) = access.execute(&credentials, ElectronicStatements::pdf(account))? else { return Ok(()) };
    /// if let Some(receipt) = AcknowledgeStatements::of(listed.value()) {
    ///     let step = access.execute(&credentials, receipt)?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(statements: &[ElectronicStatement]) -> Option<Self> {
        let receipts: Vec<_> = statements.iter().filter_map(|statement| statement.receipt().cloned()).collect();
        (!receipts.is_empty()).then_some(Self { receipts })
    }

    /// The receipts acknowledged.
    pub fn receipts(&self) -> &[StatementReceipt] {
        &self.receipts
    }
}

impl sealed::Sealed for AcknowledgeStatements {}

impl Operation for AcknowledgeStatements {
    type Output = ();
    const KIND: OperationKind = OperationKind::AcknowledgeStatements;

    /// One `HKQTG` per receipt, with the bank's "Quittungscode" where it
    /// sent one [Messages C.9.4 a)]. Refused unless every receipt belongs
    /// to the answer right before this request, in this dialog.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.offered::<HkqtgV1>()?;
        let current = |receipt: &StatementReceipt| {
            cx.last_answer().is_some_and(|(dialog, message)| receipt.dialog == *dialog && receipt.message == message)
        };
        if self.receipts.is_empty() || !self.receipts.iter().all(current) {
            let what = "a receipt of another than the immediately preceding answer";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: HkqtgV1::ID, what }));
        }
        let mut plan = Plan::new(HkqtgV1::ID);
        for receipt in &self.receipts {
            let code = receipt.code.clone().map(Bytes::new).transpose();
            let code = code.map_err(|_| Error::Invalid(EncodeError::Invalid { field: "receipt_code" }))?;
            plan = plan.segment(HkqtgV1 { receipt_code: code });
        }
        Ok(plan)
    }

    /// No data segments [Messages C.9.4 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}
