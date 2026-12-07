//! Submitting direct debits: a single debit (`HKDSE`, `HKBSE`) [Messages
//! C.10.2.5.4.1, C.10.2.5.4.2, C.10.2.6.2.1, C.10.2.6.2.2] and a batch
//! (`HKDME`, `HKBME`) [Messages C.10.3.2.2.1, C.10.3.2.2.2, C.10.3.3.2.1,
//! C.10.3.3.2.2], in the version of the scenario.

use kontofux_fints::payload::SepaDocument;
use kontofux_fints::types::{Iban, SepaDescriptor};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::debit::batch::{
    BatchDebitParametersV1, BatchDebitParametersV2, HibmeV1, HibmeV2, HibmesV1, HibmesV2, HidmeV1, HidmeV2, HidmesV1,
    HidmesV2, HkbmeV1, HkbmeV2, HkdmeV1, HkdmeV2,
};
use kontofux_fints::v3::segment::business::debit::single::{
    DebitLeadTimes, HibseV1, HibseV2, HibsesV1, HibsesV2, HidseV1, HidseV2, HidsesV1, HidsesV2, HkbseV1, HkbseV2,
    HkdseV1, HkdseV2,
};
use kontofux_fints::v3::segment::element::Bytes;
use kontofux_fints::v3::segment::group::{Btg, Kti};
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{Head, execute, head, num, refuse, text};
use super::super::transfer::debtor;
use super::{DebitTransaction, coded_lead_times, lead_times};
use crate::bank::debit::MockDirectDebit;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// What a submission carries, of either scheme and version.
struct Submission {
    account: Kti,
    descriptor: SepaDescriptor,
    document: Bytes,
    control_sum: Option<Btg>,
}

/// The version 2 parameters of a single debit or a batch: the coded lead
/// times of the scheme, no purpose codes, no schemas of their own.
fn debit_lead_times(b2b: bool) -> Result<DebitLeadTimes, EncodeError> {
    let (minimum, maximum) = coded_lead_times(b2b);
    Ok(DebitLeadTimes {
        min_lead_times: text(minimum)?,
        max_lead_times: text(maximum)?,
        purpose_codes: None,
        formats: Vec::new(),
    })
}

/// Executes a submission for the user's account (the creditor's): the
/// ledger records it, the answer says it is accepted. The order id and the
/// account; `None` if it was refused (the answer says why).
fn submit(cx: &mut Cx<'_>, transaction: Transaction, submission: &Submission, prefix: &str) -> Option<(String, Iban)> {
    let Some(account) = debtor(cx.scenario, &submission.account) else {
        refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
        return None;
    };
    let order_id = execute(cx, transaction, account.clone(), submission.document.as_bytes().to_vec(), prefix);
    cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
    Some((order_id, account))
}

/// `HKDSE`, `HKBSE`.
pub(super) struct Single;

impl DebitTransaction for Single {
    /// `HIDSES`/`HIBSES` in the scenario's version.
    fn parameters(b2b: bool, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let at = Some(reference);
        Ok(vec![match (b2b, scenario.debits.version()) {
            (false, 1) => {
                deferred(HidsesV1 { max_orders, min_signatures, security_class, parameters: lead_times()? }, at)
            }
            (false, _) => {
                let parameters = debit_lead_times(false)?;
                deferred(HidsesV2 { max_orders, min_signatures, security_class, parameters }, at)
            }
            (true, 1) => {
                deferred(HibsesV1 { max_orders, min_signatures, security_class, parameters: lead_times()? }, at)
            }
            (true, _) => {
                let parameters = debit_lead_times(true)?;
                deferred(HibsesV2 { max_orders, min_signatures, security_class, parameters }, at)
            }
        }])
    }

    /// Executes the debit, holds it as pending, and answers with its order
    /// id in the version of the request.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let version = request.head().version;
        let single = |account, descriptor, document| Submission { account, descriptor, document, control_sum: None };
        let submission = match (b2b, version) {
            (false, 1) => decode::<HkdseV1>(*request).map(|s| single(s.account, s.descriptor, s.document)),
            (false, _) => decode::<HkdseV2>(*request).map(|s| single(s.account, s.descriptor, s.document)),
            (true, 1) => decode::<HkbseV1>(*request).map(|s| single(s.account, s.descriptor, s.document)),
            (true, _) => decode::<HkbseV2>(*request).map(|s| single(s.account, s.descriptor, s.document)),
        };
        let Ok(submission) = submission else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let (transaction, prefix) =
            if b2b { (Transaction::B2bDirectDebit, "B2B") } else { (Transaction::DirectDebit, "DEBIT") };
        let Some((order_id, account)) = submit(cx, transaction, &submission, prefix) else { return Ok(()) };
        let document = SepaDocument::new(submission.descriptor, submission.document.into_bytes());
        let pending = MockDirectDebit::new(account, &order_id, document);
        cx.debits.pending.push(if b2b { pending.b2b() } else { pending });
        let (id, at) = (Some(text(&order_id)?), Some(cx.reference));
        cx.answer.data(match (b2b, version) {
            (false, 1) => deferred(HidseV1 { order_id: id }, at),
            (false, _) => deferred(HidseV2 { order_id: id }, at),
            (true, 1) => deferred(HibseV1 { order_id: id }, at),
            (true, _) => deferred(HibseV2 { order_id: id }, at),
        });
        Ok(())
    }
}

/// `HKDME`, `HKBME`.
pub(super) struct Batch;

impl DebitTransaction for Batch {
    /// `HIDMES`/`HIBMES` in the scenario's version: up to 1000 debits, the
    /// sum as the scenario requires it, no single bookings.
    fn parameters(b2b: bool, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let (required, at) = (scenario.debits.control_sum_required, Some(reference));
        let v1 = || -> Result<BatchDebitParametersV1, EncodeError> {
            Ok(BatchDebitParametersV1 {
                lead_times: lead_times()?,
                max_transactions: num(1000)?,
                control_sum_required: required,
                single_booking_allowed: false,
            })
        };
        let v2 = || -> Result<BatchDebitParametersV2, EncodeError> {
            let DebitLeadTimes { min_lead_times, max_lead_times, purpose_codes, formats } = debit_lead_times(b2b)?;
            Ok(BatchDebitParametersV2 {
                min_lead_times,
                max_lead_times,
                max_transactions: num(1000)?,
                control_sum_required: required,
                single_booking_allowed: false,
                purpose_codes,
                formats,
            })
        };
        Ok(vec![match (b2b, scenario.debits.version()) {
            (false, 1) => deferred(HidmesV1 { max_orders, min_signatures, security_class, parameters: v1()? }, at),
            (false, _) => deferred(HidmesV2 { max_orders, min_signatures, security_class, parameters: v2()? }, at),
            (true, 1) => deferred(HibmesV1 { max_orders, min_signatures, security_class, parameters: v1()? }, at),
            (true, _) => deferred(HibmesV2 { max_orders, min_signatures, security_class, parameters: v2()? }, at),
        }])
    }

    /// Executes the batch, refused where the scenario requires the sum and
    /// the order has none, and answers with its order id.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let version = request.head().version;
        macro_rules! batch {
            ($segment:ty) => {
                decode::<$segment>(*request).map(|s| Submission {
                    account: s.account,
                    descriptor: s.descriptor,
                    document: s.document,
                    control_sum: s.control_sum,
                })
            };
        }
        let submission = match (b2b, version) {
            (false, 1) => batch!(HkdmeV1),
            (false, _) => batch!(HkdmeV2),
            (true, 1) => batch!(HkbmeV1),
            (true, _) => batch!(HkbmeV2),
        };
        let Ok(submission) = submission else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if cx.scenario.debits.control_sum_required && submission.control_sum.is_none() {
            refuse(cx, 9210, "Summenfeld fehlt.");
            return Ok(());
        }
        let (transaction, prefix) = if b2b {
            (Transaction::B2bBatchDirectDebit, "B2B-BATCH")
        } else {
            (Transaction::BatchDirectDebit, "DEBITS")
        };
        let Some((order_id, _)) = submit(cx, transaction, &submission, prefix) else { return Ok(()) };
        let (id, at) = (Some(text(&order_id)?), Some(cx.reference));
        cx.answer.data(match (b2b, version) {
            (false, 1) => deferred(HidmeV1 { order_id: id }, at),
            (false, _) => deferred(HidmeV2 { order_id: id }, at),
            (true, 1) => deferred(HibmeV1 { order_id: id }, at),
            (true, _) => deferred(HibmeV2 { order_id: id }, at),
        });
        Ok(())
    }
}
