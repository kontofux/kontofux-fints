//! The transactions of an account that are not booked yet, asked for on
//! their own: `HKVMK` [Messages C.2.1.1.5], paged by touchdown points
//! [Formals B.6.3].
//!
//! The answer to a [`Statement`](super::Statement) may carry them too
//! ("Nicht gebuchte Umsätze" of `HIKAZ` and `HICAZ`, optional there); some
//! banks deliver them only this way.

use super::address::{ktv, national};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, ProtocolError};
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, Touchdown};
use crate::v3::segment::business::pending::{HivmkV1, Hkvmk, HkvmkV1};
use crate::v3::segment::{Family, Segment};

/// Asks for the transactions of an account that are not booked yet
/// (`HKVMK`): "stets sämtliche Vormerkposten des Tages", also those fetched
/// before. The request knows no period.
///
/// The bank may cut the MT942 anywhere, even inside a field: join the
/// [`PendingTransactionsPage::pending`] of all pages in order before
/// reading them ([`Collector`](crate::payload::Collector)).
///
/// Whether the bank offers it for an account, and whether it needs a TAN,
/// say the [`Capabilities`](crate::state::Capabilities) for
/// [`Service::PendingTransactions`](crate::state::Service::PendingTransactions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTransactions {
    account: AccountRef,
    without_tan: bool,
    touchdown: Option<Touchdown>,
}

impl PendingTransactions {
    /// The transactions not booked yet of an account (`&Account` or
    /// [`AccountRef`]).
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
    /// use kontofux_fints::op::PendingTransactions;
    ///
    /// let step = access.execute(&credentials, PendingTransactions::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), without_tan: false, touchdown: None }
    }

    /// The request must not make the bank ask the user for a TAN or an
    /// approval: for a request the user did not start.
    ///
    /// Where it would need `HKTAN` (the bank's `HIPINS` does not exempt it,
    /// or the bank demanded strong authentication for it before) it is
    /// refused before sending with
    /// [`NotOffered::AuthenticationRequired`](crate::error::NotOffered::AuthenticationRequired);
    /// where the bank demands it against its `HIPINS` (9075), it is an
    /// [`Error::Rejected`] and not sent again with `HKTAN`. It never
    /// returns a challenge.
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
    /// ([`PendingTransactions::without_tan`]).
    pub fn is_without_tan(&self) -> bool {
        self.without_tan
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for PendingTransactions {}

impl Operation for PendingTransactions {
    type Output = PendingTransactionsPage;
    const KIND: OperationKind = OperationKind::PendingTransactions;

    /// `HKVMK` 1 for the one account as `ktv`, "Alle Konten" `N` (its
    /// answer would not say which `HIVMK` belongs to which account), no
    /// "Maximale Anzahl Einträge" and the touchdown point of the page
    /// before. Refused before sending if the bank does not offer the
    /// transaction or the user parameter data do not permit it for the
    /// account.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkvmk>()?;
        cx.permitted(&self.account, Hkvmk::ID)?;
        let request = HkvmkV1 {
            account: ktv(&national(&self.account, cx))?,
            all_accounts: false,
            max_entries: None,
            touchdown: self.touchdown.clone(),
        };
        Ok(Plan::new(Hkvmk::ID).segment(request).unattended(self.without_tan))
    }

    /// The MT942 of `HIVMK`, of all of them in order should the bank send
    /// several (the items before and after a change of the account's
    /// currency); an empty page without one only with return code 3010,
    /// [`ProtocolError::MissingSegment`] otherwise: "no items" is a fact
    /// the bank has to state.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<PendingTransactionsPage, Error> {
        let documents = answer.responses::<HivmkV1>()?;
        if documents.is_empty() {
            return match answer.says_no_entries() && !answer.carries(HivmkV1::ID) {
                true => Ok(PendingTransactionsPage::new(None)),
                false => Err(Error::Protocol(ProtocolError::MissingSegment(HivmkV1::ID))),
            };
        }
        let bytes = documents.into_iter().flat_map(|hivmk| hivmk.pending.into_bytes()).collect();
        Ok(PendingTransactionsPage::new(Some(Payload::new(PayloadFormat::Mt942, bytes))))
    }
}

paged_by_touchdown!(PendingTransactions);

/// One answer to a [`PendingTransactions`] request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PendingTransactionsPage {
    /// A fragment of the MT942 ([`PayloadFormat::Mt942`]); `None` when the
    /// bank has no items (3010).
    pub pending: Option<Payload>,
}

impl PendingTransactionsPage {
    /// A page as the engine reads it from the bank's answer.
    pub fn new(pending: Option<Payload>) -> Self {
        Self { pending }
    }
}
