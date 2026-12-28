//! Listing the standing orders of an account: `HKCDB` [Messages
//! C.10.2.3.4], paged like any transaction with a touchdown point
//! [Formals B.6.3].

use super::StandingOrder;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::op::payment::{PainMessage, accepted_schemas};
use crate::sealed;
use crate::types::{AccountRef, Touchdown};
use crate::v3::segment::business::standing::{
    HicdbV1, HicdbV2, HicdbsV2, Hkcdb, HkcdbV1, HkcdbV2, SupportedPainMessages,
};
use crate::v3::segment::{Family, Segment};

/// Lists the standing orders of an account (`HKCDB`); the bank may cut the
/// list into pages [Messages C.10.2.3.4].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingOrders {
    account: AccountRef,
    without_tan: bool,
    touchdown: Option<Touchdown>,
}

impl StandingOrders {
    /// The standing orders of `account` (`&Account` or [`AccountRef`]).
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
    /// use kontofux_fints::op::StandingOrders;
    ///
    /// let step = access.execute(&credentials, StandingOrders::of(account))?;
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
    /// ([`StandingOrders::without_tan`]).
    pub fn is_without_tan(&self) -> bool {
        self.without_tan
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for StandingOrders {}

impl Operation for StandingOrders {
    type Output = Vec<StandingOrder>;
    const KIND: OperationKind = OperationKind::StandingOrders;

    /// `HKCDB` in version 1 or 2 (the highest both sides support;
    /// [Messages C.10.2.3.4], \[CR0540\] A.1.1.1.4) for the account, naming
    /// the pain.001 schemas the transaction accepts ("Unterstützte SEPA pain
    /// messages": those of `HICDBS` 2 where it lists any, of `HISPAS`
    /// otherwise), all orders, and the touchdown point of the page before.
    /// Reading, not an order.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkcdb>()?;
        cx.permitted(&self.account, Hkcdb::ID)?;
        let own = match version {
            2 => cx.parameters::<HicdbsV2>().map(|hicdbs| hicdbs.parameters.formats).unwrap_or_default(),
            _ => Vec::new(),
        };
        let formats = accepted_schemas(&own, cx, PainMessage::CreditTransfer);
        if formats.is_empty() {
            let what = "listing standing orders without a credit transfer schema";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkcdb::ID, what }));
        }
        let segment = HkcdbV1 {
            account: kti(&self.account, cx)?,
            formats: SupportedPainMessages(formats),
            order_id: None,
            max_entries: None,
            touchdown: self.touchdown.clone(),
        };
        let plan = Plan::new(Hkcdb::ID).unattended(self.without_tan);
        Ok(if version == 2 { plan.segment(HkcdbV2::from(segment)) } else { plan.segment(segment) })
    }

    /// One `HICDB` per order, as its next execution would be. An order the
    /// library cannot represent (an account without IBAN or national
    /// number, a schedule out of range), or that came in a version of
    /// `HICDB` it does not know, is left out and the reply marked
    /// incomplete ([`Incomplete`](crate::feedback::Incomplete)). An answer
    /// without `HICDB` is an empty list where the bank says 3010 or answers
    /// with a success code alone, as some do; with only a warning (an
    /// approval is open, 3955; there is more, 3080) it is
    /// [`Error::Rejected`], and the dialog stays open. Orders the bank sent
    /// with a warning that there are more (3000, 3080) are an incomplete list.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<StandingOrder>, Error> {
        let mut orders = answer.listed::<HicdbV1, _>(StandingOrder::listed)?;
        orders.extend(answer.listed::<HicdbV2, _>(StandingOrder::listed_v2)?);
        answer.left_out_versions(HicdbV1::ID, &[HicdbV1::VERSION, HicdbV2::VERSION]);
        answer.lists_none(HicdbV1::ID)?;
        answer.listed_in_part(HicdbV1::ID);
        Ok(orders)
    }
}

paged_by_touchdown!(StandingOrders);
