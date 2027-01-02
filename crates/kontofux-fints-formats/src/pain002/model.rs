//! The values of a payment status report.

use std::fmt;

use super::numbers::Numbers;
use crate::iso20022::Schema;
use crate::types::{Decimal, Iban};

/// A status of a group, of a payment information block or of one
/// transaction: the ISO 20022 code, classified. [`Status::code`] gives the
/// code back as the bank sent it.
///
/// The positive codes follow each other in this order where a bank sends
/// several ([DK 2.2.3.10.1]): received, accepted after the technical check,
/// accepted after the customer profile check (or with a change), in
/// process, settled. Only the last says that the money has moved.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Status {
    /// `RCVD`: the bank has the document and has not checked it yet; used on
    /// the document level only.
    Received,
    /// `ACTC`: the syntax check passed; nothing is decided yet. Document and
    /// block level only.
    AcceptedTechnicalValidation,
    /// `ACCP`: the syntax and customer profile checks passed.
    AcceptedCustomerProfile,
    /// `ACWC`: accepted, but the bank changed something (a date, an
    /// instrument); `AddtlInf` says what, and the user should see it.
    AcceptedWithChange,
    /// `ACSP`: the order is being executed, the booking in preparation.
    AcceptedSettlementInProcess,
    /// `ACSC`: booked on the customer's account: the money has moved.
    AcceptedSettlementCompleted,
    /// `ACCC`: settled on the creditor's account.
    AcceptedCreditSettlementCompleted,
    /// `PART`: the transactions or blocks below have different statuses.
    Partial,
    /// `PDNG`: pending.
    Pending,
    /// `RJCT`: rejected; final.
    Rejected,
    /// Verification of Payee: the name matches (`RCVC`, on the group level
    /// "received, verification completed": every transaction matches).
    PayeeMatch,
    /// Verification of Payee: the name matches closely (`RVMC`).
    PayeeCloseMatch,
    /// Verification of Payee: the name does not match (`RVNM`).
    PayeeNoMatch,
    /// Verification of Payee: the check was not possible (`RVNA`).
    PayeeNotApplicable,
    /// Verification of Payee, group or block level: the verification is
    /// complete, with mismatches (`RVCM`, [DK 26.11 2.2.6.4]); the
    /// transactions listed say which.
    PayeeVerifiedWithMismatches,
    /// A code this version has no name for, as the bank sent it.
    Other(String),
}

impl Status {
    /// The known codes and their statuses.
    const CODES: [(&'static str, Self); 15] = [
        ("RCVD", Self::Received),
        ("ACTC", Self::AcceptedTechnicalValidation),
        ("ACCP", Self::AcceptedCustomerProfile),
        ("ACWC", Self::AcceptedWithChange),
        ("ACSP", Self::AcceptedSettlementInProcess),
        ("ACSC", Self::AcceptedSettlementCompleted),
        ("ACCC", Self::AcceptedCreditSettlementCompleted),
        ("PART", Self::Partial),
        ("PDNG", Self::Pending),
        ("RJCT", Self::Rejected),
        ("RCVC", Self::PayeeMatch),
        ("RVMC", Self::PayeeCloseMatch),
        ("RVNM", Self::PayeeNoMatch),
        ("RVNA", Self::PayeeNotApplicable),
        ("RVCM", Self::PayeeVerifiedWithMismatches),
    ];

    /// Classifies a status code.
    pub fn from_code(code: &str) -> Self {
        Self::CODES
            .iter()
            .find(|(known, _)| *known == code)
            .map_or_else(|| Self::Other(code.to_owned()), |(_, status)| status.clone())
    }

    /// The code, as the bank sent it.
    pub fn code(&self) -> &str {
        match self {
            Self::Other(code) => code,
            known => Self::CODES.iter().find(|(_, status)| status == known).map_or("", |(code, _)| code),
        }
    }

    /// Whether the status is one of the positive codes `ACTC` to `ACCC`
    /// (accepted in some form). Which stage was reached is the variant.
    pub fn is_accepted(&self) -> bool {
        matches!(
            self,
            Self::AcceptedTechnicalValidation
                | Self::AcceptedCustomerProfile
                | Self::AcceptedWithChange
                | Self::AcceptedSettlementInProcess
                | Self::AcceptedSettlementCompleted
                | Self::AcceptedCreditSettlementCompleted
        )
    }
}

/// The status of one transaction of the original document.
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionStatus {
    pub(crate) payment_information_id: Option<String>,
    pub(crate) instruction_id: Option<String>,
    pub(crate) end_to_end_id: Option<String>,
    pub(crate) status: Status,
    pub(crate) reasons: Vec<String>,
    pub(crate) additional_information: Vec<String>,
    pub(crate) creditor_name: Option<String>,
    pub(crate) creditor_iban: Option<Iban>,
    pub(crate) verified_name: Option<String>,
}

impl TransactionStatus {
    /// The payment information identification of the block the transaction
    /// was in (`OrgnlPmtInfId` of its `OrgnlPmtInfAndSts`).
    pub fn payment_information_id(&self) -> Option<&str> {
        self.payment_information_id.as_deref()
    }

    /// The instruction identification of the transaction in the original
    /// document (`OrgnlInstrId`), for correlating where end-to-end
    /// identifications are not unique (`NOTPROVIDED`).
    pub fn instruction_id(&self) -> Option<&str> {
        self.instruction_id.as_deref()
    }

    /// The end-to-end identification of the transaction in the original
    /// document.
    pub fn end_to_end_id(&self) -> Option<&str> {
        self.end_to_end_id.as_deref()
    }

    /// The status.
    pub fn status(&self) -> &Status {
        &self.status
    }

    /// The reason codes (ISO 20022 external status reason codes, for
    /// example `AC01` for an incorrect account number).
    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }

    /// The bank's free-text explanations.
    pub fn additional_information(&self) -> &[String] {
        &self.additional_information
    }

    /// The payee's name as the original document had it.
    pub fn creditor_name(&self) -> Option<&str> {
        self.creditor_name.as_deref()
    }

    /// The payee's account.
    pub fn creditor_iban(&self) -> Option<&Iban> {
        self.creditor_iban.as_ref()
    }

    /// Verification of Payee, close match (`RVMC`): the name the payee's
    /// bank has on record, to be shown to the user. `None` for any other
    /// status.
    pub fn verified_name(&self) -> Option<&str> {
        self.verified_name.as_deref()
    }
}

impl fmt::Debug for TransactionStatus {
    /// Names and accounts are not printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransactionStatus")
            .field("status", &self.status)
            .field("reasons", &self.reasons)
            .finish_non_exhaustive()
    }
}

/// The status of one payment information block of the original document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentInformationStatus {
    pub(crate) id: Option<String>,
    pub(crate) status: Option<Status>,
    pub(crate) reasons: Vec<String>,
    pub(super) numbers: Numbers,
}

impl PaymentInformationStatus {
    /// The payment information identification in the original document
    /// (`OrgnlPmtInfId`).
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// The status of the block, where the bank gives one (`PmtInfSts`).
    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// The reason codes for the status of the block.
    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }

    /// How many transactions the block of the original document has
    /// (`OrgnlNbOfTxs`), where the bank says so. `None` also for a number
    /// that could not be used ([`Self::has_doubtful_numbers`]).
    pub fn original_transaction_count(&self) -> Option<u32> {
        self.numbers.transactions
    }

    /// The sum of the amounts in the block of the original document
    /// (`OrgnlCtrlSum`), as [`Self::original_transaction_count`].
    pub fn original_control_sum(&self) -> Option<Decimal> {
        self.numbers.control_sum
    }

    /// How many transactions of the block have which status
    /// (`NbOfTxsPerSts`), as [`StatusReport::transactions_per_status`].
    pub fn transactions_per_status(&self) -> &[(Status, u32)] {
        &self.numbers.per_status
    }

    /// Whether a number of this block could not be read, is repeated or
    /// contradicts another one, as [`StatusReport::has_doubtful_numbers`].
    pub fn has_doubtful_numbers(&self) -> bool {
        self.numbers.doubtful
    }
}

/// A payment status report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReport {
    pub(crate) original_message_id: Option<String>,
    pub(crate) original_schema: Option<Schema>,
    pub(crate) group_status: Option<Status>,
    pub(crate) group_reasons: Vec<String>,
    pub(crate) payment_information: Vec<PaymentInformationStatus>,
    pub(crate) transactions: Vec<TransactionStatus>,
    pub(super) numbers: Numbers,
}

impl StatusReport {
    /// The message identification of the document the report is about.
    pub fn original_message_id(&self) -> Option<&str> {
        self.original_message_id.as_deref()
    }

    /// The schema of the document the report is about.
    pub fn original_schema(&self) -> Option<Schema> {
        self.original_schema
    }

    /// The status of the document as a whole, where the bank gives one.
    pub fn group_status(&self) -> Option<&Status> {
        self.group_status.as_ref()
    }

    /// The reason codes for the status of the document as a whole (for
    /// example `FF01` for a document that is not valid).
    pub fn group_reasons(&self) -> &[String] {
        &self.group_reasons
    }

    /// The status of each payment information block the bank reports on,
    /// in document order.
    pub fn payment_information(&self) -> &[PaymentInformationStatus] {
        &self.payment_information
    }

    /// The status of each transaction the bank reports on, in document
    /// order.
    pub fn transactions(&self) -> &[TransactionStatus] {
        &self.transactions
    }

    /// How many transactions the original document has (`OrgnlNbOfTxs`),
    /// where the bank says so. `None` also for a number that could not be
    /// used ([`Self::has_doubtful_numbers`]).
    pub fn original_transaction_count(&self) -> Option<u32> {
        self.numbers.transactions
    }

    /// The sum of the amounts in the original document (`OrgnlCtrlSum`),
    /// whatever their currencies, as [`Self::original_transaction_count`].
    pub fn original_control_sum(&self) -> Option<Decimal> {
        self.numbers.control_sum
    }

    /// How many transactions of the original document have which status
    /// (`NbOfTxsPerSts`), in document order; empty where the bank does not
    /// say. Also transactions count that are not listed in
    /// [`Self::transactions`]; where a report comes in steps, those of all
    /// steps so far [VOP D].
    ///
    /// The numbers need not add up to
    /// [`Self::original_transaction_count`]: a bank may name only some
    /// statuses. A number that could not be read is missing here, and
    /// [`Self::has_doubtful_numbers`] says so; one without a status has an
    /// empty [`Status::Other`].
    pub fn transactions_per_status(&self) -> &[(Status, u32)] {
        &self.numbers.per_status
    }

    /// Whether a number of the document or of one of its blocks could not
    /// be read, is repeated or contradicts another one. **Conclude nothing
    /// from the numbers then**, and nothing from a transaction that is not
    /// listed. Each case is in the diagnostics as well, with the element it
    /// is about; the [module](super) says what contradicts what.
    pub fn has_doubtful_numbers(&self) -> bool {
        self.numbers.doubtful || self.payment_information.iter().any(PaymentInformationStatus::has_doubtful_numbers)
    }
}
