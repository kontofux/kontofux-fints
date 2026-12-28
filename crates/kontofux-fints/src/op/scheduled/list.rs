//! Listing the pending scheduled transfers of an account (`HKCSB`)
//! [Messages C.10.2.2.3], paged like any transaction with a touchdown point
//! [Formals B.6.3].

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::instant::payment_status;
use crate::op::payment::{self, PainMessage};
use crate::op::standing::account;
use crate::op::{Cancellation, PaymentStatus};
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, OrderId, Touchdown};
use crate::v3::segment::business::scheduled::{HicsbV1, HicsbV2, HicsbsV2, Hkcsb, HkcsbV1, HkcsbV2};
use crate::v3::segment::business::standing::SupportedPainMessages;
use crate::v3::segment::{Family, Segment};

/// Lists the pending scheduled transfers of an account (`HKCSB`): those
/// submitted ([`super::ScheduledTransfer`]) and not yet executed, each with
/// its document [Messages C.10.2.2.3]. The bank may cut the list into
/// pages. What a [`super::ModifyScheduledTransfer`] or
/// [`super::DeleteScheduledTransfer`] acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledTransfers {
    account: AccountRef,
    without_tan: bool,
    touchdown: Option<Touchdown>,
}

impl ScheduledTransfers {
    /// The pending scheduled transfers of `account`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// use kontofux_fints::op::ScheduledTransfers;
    ///
    /// let step = access.execute(&credentials, ScheduledTransfers::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), without_tan: false, touchdown: None }
    }

    /// The request must not make the bank ask the user for a TAN or an
    /// approval, as
    /// [`PendingTransactions::without_tan`](crate::op::PendingTransactions::without_tan):
    /// for a list the user did not ask for. Refused before sending
    /// ([`NotOffered::AuthenticationRequired`]) where it would carry
    /// `HKTAN`; an [`Error::Rejected`] with 9075, not sent again, where the
    /// bank demands one against its `HIPINS`; never a challenge.
    #[must_use]
    pub fn without_tan(mut self) -> Self {
        self.without_tan = true;
        self
    }

    /// The account asked about.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// Whether the request must not need a TAN
    /// ([`ScheduledTransfers::without_tan`]).
    pub fn is_without_tan(&self) -> bool {
        self.without_tan
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

/// A pending scheduled transfer as the bank lists it (`HICSB`), or as the
/// application knows it by its order id ([`PendingTransfer::from_order_id`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTransfer {
    pub(super) account: AccountRef,
    pub(super) document: Option<Payload>,
    pub(super) order_id: Option<OrderId>,
    deletable: Option<bool>,
    changeable: Option<bool>,
    cancellation: Option<Cancellation>,
    status: Option<PaymentStatus>,
}

impl PendingTransfer {
    /// A pending scheduled transfer of `account` known only by the bank's
    /// id, without listing it again: from the receipt of its submission
    /// ([`OrderReceipt::order_id`](crate::op::OrderReceipt::order_id)) or
    /// from an earlier listing the application kept.
    ///
    /// It can be changed like a listed one (the change carries the whole new
    /// transfer, [`ModifyScheduledTransfer`](super::ModifyScheduledTransfer)).
    /// It can be deleted ([`DeleteScheduledTransfer`](super::DeleteScheduledTransfer))
    /// where the bank does not ask for the transfer's data with the
    /// deletion ("Senden der Auftragsdaten erforderlich" `N` in `HICSLS`
    /// [Messages C.10.2.2.4]); where it does, the deletion is refused before
    /// sending ([`NotOffered`](crate::error::NotOffered)): list the
    /// transfers and delete the listed one, or give the transfer the
    /// document it was listed with ([`Self::with_document`]).
    pub fn from_order_id(account: AccountRef, order_id: OrderId) -> Self {
        Self {
            account,
            document: None,
            order_id: Some(order_id),
            deletable: None,
            changeable: None,
            cancellation: None,
            status: None,
        }
    }

    /// The transfer with the document the bank listed it with (`HICSB`) and
    /// the application kept: a deletion of a transfer known by its id
    /// ([`Self::from_order_id`]) sends it back where the bank asks for the
    /// transfer's data [Messages C.10.2.2.4].
    #[must_use]
    pub fn with_document(mut self, document: Payload) -> Self {
        self.document = Some(document);
        self
    }

    /// The debited account.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The transfer's pain.001 document, under the schema the bank listed
    /// it in (which a change or a deletion must use); `None` for a transfer
    /// known only by its id ([`PendingTransfer::from_order_id`]).
    pub fn document(&self) -> Option<&Payload> {
        self.document.as_ref()
    }

    /// The bank's id of the transfer, needed to change or delete it. A
    /// transfer listed without one cannot be changed by FinTS.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// Whether the bank allows deleting the transfer ("Auftrag löschbar",
    /// version 1); `None`: the bank did not say.
    pub fn deletable(&self) -> Option<bool> {
        self.deletable
    }

    /// Whether the bank allows changing the transfer ("Auftrag änderbar");
    /// `None`: the bank did not say.
    pub fn changeable(&self) -> Option<bool> {
        self.changeable
    }

    /// How the execution can still be prevented ("SEPA-C-Code", version 2).
    pub fn cancellation(&self) -> Option<Cancellation> {
        self.cancellation
    }

    /// The state of the transfer ("Status SEPA-Auftrag", version 2).
    pub fn status(&self) -> Option<PaymentStatus> {
        self.status
    }
}

impl sealed::Sealed for ScheduledTransfers {}

impl Operation for ScheduledTransfers {
    type Output = Vec<PendingTransfer>;
    const KIND: OperationKind = OperationKind::ScheduledTransfers;

    /// `HKCSB` for the account, naming the pain.001 schemas the client
    /// reads (those of `HICSBS` version 2, or of `HISPAS`), no period, no
    /// limit, and the touchdown point of the page before. Reading, not an
    /// order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkcsb>()?;
        cx.permitted(&self.account, Hkcsb::ID)?;
        let own = match version {
            1 => Vec::new(),
            _ => cx.parameters::<HicsbsV2>().map(|hicsbs| hicsbs.parameters.formats).unwrap_or_default(),
        };
        let formats = payment::accepted_schemas(&own, cx, PainMessage::CreditTransfer);
        if formats.is_empty() {
            let what = "listing scheduled transfers without a credit transfer schema";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcsb::ID, what }));
        }
        let (account, formats, touchdown) =
            (kti(&self.account, cx)?, SupportedPainMessages(formats), self.touchdown.clone());
        let plan = Plan::new(Hkcsb::ID).unattended(self.without_tan);
        Ok(match version {
            1 => plan.segment(HkcsbV1 { account, formats, from: None, until: None, max_entries: None, touchdown }),
            _ => plan.segment(HkcsbV2 { account, formats, from: None, until: None, max_entries: None, touchdown }),
        })
    }

    /// One `HICSB` per pending transfer. A transfer whose account the
    /// library cannot represent, or that came in a version of `HICSB` it
    /// does not know, is left out and the reply marked incomplete
    /// ([`Incomplete`](crate::feedback::Incomplete)). An answer without
    /// `HICSB` is an empty list where the bank says 3010 or answers with a
    /// success code alone, as some do; with only a warning (an approval is
    /// open, 3955; there is more, 3080) it is [`Error::Rejected`],
    /// and the dialog stays open. Transfers the bank sent with a warning
    /// that there are more (3000, 3080) are an incomplete list.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<PendingTransfer>, Error> {
        let mut transfers = answer.listed::<HicsbV1, _>(|hicsb| {
            let listed = listing(&hicsb.account, hicsb.descriptor, hicsb.document, hicsb.order_id)?;
            Some(PendingTransfer { deletable: hicsb.deletable, changeable: hicsb.changeable, ..listed })
        })?;
        transfers.extend(answer.listed::<HicsbV2, _>(|hicsb| {
            let listed = listing(&hicsb.account, hicsb.descriptor, hicsb.document, hicsb.order_id)?;
            Some(PendingTransfer {
                cancellation: hicsb.cancellation.and_then(Cancellation::listed),
                changeable: hicsb.changeable,
                status: hicsb.status.map(payment_status),
                ..listed
            })
        })?);
        answer.left_out_versions(HicsbV1::ID, &[HicsbV1::VERSION, HicsbV2::VERSION]);
        answer.lists_none(HicsbV1::ID)?;
        answer.listed_in_part(HicsbV1::ID);
        Ok(transfers)
    }
}

/// What both versions of `HICSB` say.
fn listing(
    kti: &crate::v3::segment::group::Kti,
    descriptor: crate::types::SepaDescriptor,
    document: crate::v3::segment::element::Bytes,
    order_id: Option<crate::v3::segment::business::OrderId>,
) -> Option<PendingTransfer> {
    Some(PendingTransfer {
        account: account(kti)?,
        document: Some(Payload::new(PayloadFormat::Sepa(descriptor), document.into_bytes())),
        order_id: order_id.map(|id| OrderId::from_wire(id.as_str().to_owned())),
        deletable: None,
        changeable: None,
        cancellation: None,
        status: None,
    })
}

paged_by_touchdown!(ScheduledTransfers);
