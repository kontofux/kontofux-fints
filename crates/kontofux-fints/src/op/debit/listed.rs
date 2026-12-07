//! The pending direct debits and batches as the bank lists them (`HIDBS`,
//! `HIBBS`, `HIDMB`, `HIBMB`) [Messages C.10.2.5.4.5, C.10.2.5.4.6,
//! C.10.2.6.2.4, C.10.2.6.2.5, C.10.3.2.2.4, C.10.3.3.2.3], and how the
//! library reads them from the response segments.

use super::DebitScheme;
use crate::dialog::plan::AnswerCx;
use crate::error::Error;
use crate::op::PaymentStatus;
use crate::op::instant::payment_status;
use crate::op::standing::account;
use crate::payload::{Payload, PayloadFormat};
use crate::types::{AccountRef, Amount, Date, OrderId, SepaDescriptor};
use crate::v3::segment::Segment;
use crate::v3::segment::business::OrderId as WireOrderId;
use crate::v3::segment::business::debit::list::{HibbsV1, HibbsV2, HibmbV1, HidbsV1, HidbsV2, HidmbV1};
use crate::v3::segment::business::instant::CancellationCode;
use crate::v3::segment::element::Bytes;

/// How the execution of a pending debit can still be prevented ("SEPA-C-
/// Code", element version 1 [Messages D]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Cancellation {
    /// 1: Reversal.
    Reversal,
    /// 2: Revocation.
    Revocation,
    /// 3: Delete: the debit can be cancelled ([`super::CancelDirectDebit`]).
    Delete,
}

/// A pending single direct debit as the bank lists it (`HIDBS`, `HIBBS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledDebit {
    pub(crate) account: AccountRef,
    pub(crate) scheme: DebitScheme,
    pub(crate) document: Payload,
    pub(crate) order_id: Option<OrderId>,
    pub(crate) deletable: Option<bool>,
    pub(crate) changeable: Option<bool>,
    pub(crate) cancellation: Option<Cancellation>,
    pub(crate) status: Option<PaymentStatus>,
}

impl ScheduledDebit {
    /// The creditor's account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The scheme the debit was listed under.
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The debit's pain.008 document, under the schema the bank listed it
    /// in (which a change or a cancellation must use).
    pub fn document(&self) -> &Payload {
        &self.document
    }

    /// The bank's id of the debit, needed to change or cancel it.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// Whether the bank allows cancelling the debit ("Auftrag löschbar",
    /// version 1); `None`: the bank did not say.
    pub fn deletable(&self) -> Option<bool> {
        self.deletable
    }

    /// Whether the bank allows changing the debit ("Auftrag änderbar");
    /// `None`: the bank did not say.
    pub fn changeable(&self) -> Option<bool> {
        self.changeable
    }

    /// How the execution can still be prevented ("SEPA-C-Code", version 2).
    pub fn cancellation(&self) -> Option<Cancellation> {
        self.cancellation
    }

    /// The state of the debit ("Status SEPA-Auftrag", version 2: one of the
    /// first five states of [`PaymentStatus`]).
    pub fn status(&self) -> Option<PaymentStatus> {
        self.status
    }
}

/// A pending batch of direct debits as the bank lists it (`HIDMB`,
/// `HIBMB`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledDebitBatch {
    pub(crate) order_id: OrderId,
    pub(crate) account: AccountRef,
    pub(crate) scheme: DebitScheme,
    pub(crate) submitted: Date,
    pub(crate) collection: Date,
    pub(crate) count: u32,
    pub(crate) total: Amount,
}

impl ScheduledDebitBatch {
    /// The bank's id of the batch, needed to cancel it.
    pub fn order_id(&self) -> &OrderId {
        &self.order_id
    }

    /// The creditor's account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The scheme the batch was listed under.
    pub fn scheme(&self) -> DebitScheme {
        self.scheme
    }

    /// The day the batch was submitted ("Einreichungsdatum").
    pub fn submitted(&self) -> Date {
        self.submitted
    }

    /// The collection date ("Ausführungsdatum", `<ReqdColltnDt>`).
    pub fn collection(&self) -> Date {
        self.collection
    }

    /// The number of debits (`<NbOfTxs>`).
    pub fn count(&self) -> u32 {
        self.count
    }

    /// The sum of the debits (`<CtrlSum>`).
    pub fn total(&self) -> Amount {
        self.total
    }
}

impl Cancellation {
    /// "SEPA-C-Code" of a listing: element version 1 knows reversal,
    /// revocation and delete; recall belongs to version 2, which the codec
    /// refuses in `HIDBS`/`HIBBS` version 2 [Messages D "SEPA-C-Code"].
    pub(crate) fn listed(code: CancellationCode) -> Option<Self> {
        match code {
            CancellationCode::Reversal => Some(Self::Reversal),
            CancellationCode::Revocation => Some(Self::Revocation),
            CancellationCode::Delete => Some(Self::Delete),
            _ => None,
        }
    }
}

/// What every listing of a single debit says, of either scheme and
/// version.
struct Listing {
    account: AccountRef,
    descriptor: SepaDescriptor,
    document: Bytes,
    order_id: Option<WireOrderId>,
}

impl Listing {
    fn into_debit(self, scheme: DebitScheme) -> ScheduledDebit {
        ScheduledDebit {
            account: self.account,
            scheme,
            document: Payload::new(PayloadFormat::Sepa(self.descriptor), self.document.into_bytes()),
            order_id: self.order_id.map(|id| OrderId::from_wire(id.as_str().to_owned())),
            deletable: None,
            changeable: None,
            cancellation: None,
            status: None,
        }
    }
}

/// A response segment that lists one pending single debit.
trait ListedDebit: Segment {
    /// The debit; `None` for one whose account the library cannot
    /// represent (without IBAN or national number).
    fn debit(self) -> Option<ScheduledDebit>;
}

/// Version 1: "Auftrag löschbar" and "Auftrag änderbar" [Messages
/// C.10.2.5.4.5].
macro_rules! listed_v1 {
    ($($segment:ty => $scheme:ident),+) => {$(
        impl ListedDebit for $segment {
            fn debit(self) -> Option<ScheduledDebit> {
                let account = account(&self.account)?;
                let listing = Listing { account, descriptor: self.descriptor, document: self.document, order_id: self.order_id };
                let debit = listing.into_debit(DebitScheme::$scheme);
                Some(ScheduledDebit { deletable: self.deletable, changeable: self.changeable, ..debit })
            }
        }
    )+};
}

/// Version 2: "SEPA-C-Code", "Auftrag änderbar" and "Status SEPA-Auftrag"
/// [Messages C.10.2.5.4.6].
macro_rules! listed_v2 {
    ($($segment:ty => $scheme:ident),+) => {$(
        impl ListedDebit for $segment {
            fn debit(self) -> Option<ScheduledDebit> {
                let account = account(&self.account)?;
                let listing = Listing { account, descriptor: self.descriptor, document: self.document, order_id: self.order_id };
                let debit = listing.into_debit(DebitScheme::$scheme);
                Some(ScheduledDebit {
                    cancellation: self.cancellation.and_then(Cancellation::listed),
                    changeable: self.changeable,
                    status: self.status.map(payment_status),
                    ..debit
                })
            }
        }
    )+};
}

listed_v1!(HidbsV1 => Core, HibbsV1 => B2b);
listed_v2!(HidbsV2 => Core, HibbsV2 => B2b);

/// The pending single debits of an answer, in message order: every
/// `HIDBS`/`HIBBS` of either version [Messages C.10.2.5.4.5,
/// C.10.2.5.4.6, C.10.2.6.2.4, C.10.2.6.2.5].
pub(super) fn debits(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ScheduledDebit>, Error> {
    let mut debits = answer.listed::<HidbsV1, _>(ListedDebit::debit)?;
    debits.extend(answer.listed::<HidbsV2, _>(ListedDebit::debit)?);
    debits.extend(answer.listed::<HibbsV1, _>(ListedDebit::debit)?);
    debits.extend(answer.listed::<HibbsV2, _>(ListedDebit::debit)?);
    Ok(debits)
}

/// A response segment that lists one pending batch: `HIDMB`, `HIBMB`
/// [Messages C.10.3.2.2.4, C.10.3.3.2.3].
trait ListedBatch: Segment {
    /// The batch; `None` for one whose account the library cannot
    /// represent.
    fn batch(self) -> Option<ScheduledDebitBatch>;
}

macro_rules! listed_batch {
    ($($segment:ty => $scheme:ident),+) => {$(
        impl ListedBatch for $segment {
            fn batch(self) -> Option<ScheduledDebitBatch> {
                Some(ScheduledDebitBatch {
                    order_id: OrderId::from_wire(self.order_id.as_str().to_owned()),
                    account: account(&self.account)?,
                    scheme: DebitScheme::$scheme,
                    submitted: self.submitted,
                    collection: self.collection,
                    count: u32::try_from(self.count.get()).ok()?,
                    total: Amount { value: self.total.value, currency: self.total.currency },
                })
            }
        }
    )+};
}

listed_batch!(HidmbV1 => Core, HibmbV1 => B2b);

/// The pending batches of an answer, in message order. A batch whose
/// account the library cannot represent is left out and the reply marked
/// incomplete.
pub(super) fn batches(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<ScheduledDebitBatch>, Error> {
    let mut batches = answer.listed::<HidmbV1, _>(ListedBatch::batch)?;
    batches.extend(answer.listed::<HibmbV1, _>(ListedBatch::batch)?);
    Ok(batches)
}
