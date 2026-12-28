//! The direct debit transactions of the mock bank [Messages C.10.2.5,
//! C.10.2.6, C.10.3.2, C.10.3.3]: one handler per request segment, CORE and
//! B2B alike, over the debits the bank holds ([`DebitBook`]).
//!
//! - submissions (`HKDSE`, `HKBSE`, `HKDME`, `HKBME`) are executed and
//!   answered with the order id; a single debit is held as pending from
//!   then on (a batch is executed only: the pending batches the bank lists
//!   are the scenario's);
//! - listings (`HKDBS`, `HKBBS` paged with touchdown points, `HKDMB`,
//!   `HKBMB`) show the debits and batches of the named account and scheme;
//! - changes (`HKDSA`, `HKBSA`) replace a pending debit's document, and
//!   cancellations (`HKDSL`, `HKBSL`, `HKDML`, `HKBML`) remove it; both
//!   find it by its order id and are recorded in the ledger under that id.
//!
//! The parameters are version 2 unless the scenario chooses version 1
//! ([`Scenario::debit_version`]), with the lead times of the standard's
//! examples, no schemas of their own (`HISPAS` applies), and the sum and
//! order data requirements of the scenario.
//!
//! [`DebitBook`]: crate::bank::debit::DebitBook
//! [`Scenario::debit_version`]: crate::bank::Scenario::debit_version

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::debit::SequenceLeadTimes;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{num, refuse};
use super::{Cx, Handler};
use crate::bank::debit::MockDirectDebit;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::Deferred;
use crate::bank::transaction::Transaction;

mod cancel;
mod list;
mod modify;
pub(super) mod returned;
mod submit;

/// A direct debit transaction, CORE and B2B alike: `b2b` says which
/// scheme's segments a call is about.
trait DebitTransaction {
    /// The transaction's parameter segment in the BPD.
    fn parameters(b2b: bool, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError>;

    /// The page a request asks for ([`Handler::page`]).
    fn page(b2b: bool, request: &RawSegment<'_, '_>) -> u32 {
        let _ = (b2b, request);
        1
    }

    /// Executes the request segment.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError>;
}

/// Declares the handlers of the direct debit transactions: each one the
/// [`DebitTransaction`] of its scheme.
macro_rules! debit_handlers {
    ($($(#[$meta:meta])* $name:ident => $transaction:ident, $implementation:ty, $b2b:literal;)+) => {
        $(
            $(#[$meta])*
            pub(crate) struct $name;

            impl Handler for $name {
                fn transaction(&self) -> Transaction {
                    Transaction::$transaction
                }

                fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
                    <$implementation>::parameters($b2b, scenario, reference)
                }

                fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
                    <$implementation>::page($b2b, request)
                }

                fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
                    <$implementation>::handle($b2b, cx, request)
                }
            }
        )+
    };
}

debit_handlers! {
    /// `HKDSE`: a single CORE debit, answered with `HIDSE` and its order id.
    DirectDebit => DirectDebit, submit::Single, false;
    /// `HKBSE`: a single B2B debit, answered with `HIBSE`.
    B2bDirectDebit => B2bDirectDebit, submit::Single, true;
    /// `HKDME`: a CORE batch, answered with `HIDME`.
    BatchDirectDebit => BatchDirectDebit, submit::Batch, false;
    /// `HKBME`: a B2B batch, answered with `HIBME`.
    B2bBatchDirectDebit => B2bBatchDirectDebit, submit::Batch, true;
    /// `HKDBS`: the pending CORE debits, one `HIDBS` each, paged.
    ScheduledDebits => ScheduledDebits, list::Debits, false;
    /// `HKBBS`: the pending B2B debits, one `HIBBS` each, paged.
    ScheduledB2bDebits => ScheduledB2bDebits, list::Debits, true;
    /// `HKDMB`: the pending CORE batches, one `HIDMB` each.
    DebitBatches => DebitBatches, list::Batches, false;
    /// `HKBMB`: the pending B2B batches, one `HIBMB` each.
    B2bDebitBatches => B2bDebitBatches, list::Batches, true;
    /// `HKDSA`: a change of a pending CORE debit, answered with `HIDSA`.
    ModifyDirectDebit => ModifyDirectDebit, modify::Modify, false;
    /// `HKBSA`: a change of a pending B2B debit, answered with `HIBSA`.
    ModifyB2bDirectDebit => ModifyB2bDirectDebit, modify::Modify, true;
    /// `HKDSL`: the cancellation of a pending CORE debit.
    CancelDirectDebit => CancelDirectDebit, cancel::Single, false;
    /// `HKBSL`: the cancellation of a pending B2B debit.
    CancelB2bDirectDebit => CancelB2bDirectDebit, cancel::Single, true;
    /// `HKDML`: the cancellation of a pending CORE batch.
    CancelDebitBatch => CancelDebitBatch, cancel::Batch, false;
    /// `HKBML`: the cancellation of a pending B2B batch.
    CancelB2bDebitBatch => CancelB2bDebitBatch, cancel::Batch, true;
}

/// The lead times of version 1 in business days (minima) and calendar
/// days (maxima): FNAL/RCUR at least 2, FRST/OOFF at least 5, both at most
/// 90 [Messages D "Minimale Vorlaufzeit FNAL/RCUR" and siblings].
fn lead_times() -> Result<SequenceLeadTimes, EncodeError> {
    Ok(SequenceLeadTimes { min_recurring: num(2)?, max_recurring: num(90)?, min_first: num(5)?, max_first: num(90)? })
}

/// The coded lead times of version 2, from the examples of the standard
/// [Messages D "Minimale Vorlaufzeit SEPA-Lastschrift", "… Firmenlastschrift"]:
/// minimum and maximum, CORE with the scheme field, B2B without.
fn coded_lead_times(b2b: bool) -> (&'static str, &'static str) {
    match b2b {
        false => ("0;1;2;120000;0;2;5;120000", "0;0;90"),
        true => ("0;1;120000", "0;90"),
    }
}

/// The index of the pending debit of the scheme with `order_id`, if the
/// bank holds it and `allowed` does not forbid the request; otherwise the
/// refusal is in the answer.
fn pending(
    cx: &mut Cx<'_>,
    b2b: bool,
    order_id: &str,
    allowed: impl Fn(&MockDirectDebit) -> Option<bool>,
) -> Option<usize> {
    let found = cx.debits.pending.iter().position(|debit| debit.b2b == b2b && debit.order_id == order_id);
    match found {
        None => refuse(cx, 9210, "Lastschrift existiert nicht."),
        Some(index) if cx.debits.pending.get(index).and_then(&allowed) == Some(false) => {
            refuse(cx, 9010, "Die Lastschrift kann so nicht geändert werden.");
        }
        Some(index) => return Some(index),
    }
    None
}
