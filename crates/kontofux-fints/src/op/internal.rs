//! Transfers to the accounts the bank keeps as recipients for the user's
//! account ("SEPA-Übertrag", usually the user's own accounts at the same
//! bank): the list of the accounts (`HKCUB`) [Messages C.10.2.8.2.1] and
//! the transfer to one of them (`HKCUM`) [Messages C.10.2.8.2.2].

use super::address::kti;
use super::payment::{self, Dated, order_schema};
use super::receipt::OrderReceipt;
use super::standing;
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::payload::SepaDocument;
use crate::sealed;
use crate::state::SepaOrder;
use crate::types::{AccountRef, OrderRef, Touchdown};
use crate::v3::segment::business::internal::{HicubV1, Hkcub, HkcubV1, Hkcum, HkcumV1, RecipientDetails};
use crate::v3::segment::{Family, Segment};

/// Lists the accounts the bank accepts as recipients of an
/// [`InternalTransfer`] from an account (`HKCUB`). The bank may cut the list
/// into pages.
///
/// The bank keeps the list, and it changes on other ways too (on paper, at
/// a terminal). Fetch it before every transfer: "Vor der Überweisung auf
/// ein Empfängerkonto hat eine Abholung des aktuellen Bestandes zu
/// erfolgen" [Messages C.10.2.8.2.2].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipientAccounts {
    account: AccountRef,
    without_tan: bool,
    touchdown: Option<Touchdown>,
}

impl RecipientAccounts {
    /// The accounts that transfers from `account` (`&Account` or
    /// [`AccountRef`]) may go to.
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
    /// use kontofux_fints::op::RecipientAccounts;
    ///
    /// let step = access.execute(&credentials, RecipientAccounts::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(account: impl Into<AccountRef>) -> Self {
        Self { account: account.into(), without_tan: false, touchdown: None }
    }

    /// The request must not make the bank ask the user for a TAN or an
    /// approval, as
    /// [`PendingTransactions::without_tan`](super::PendingTransactions::without_tan):
    /// refused before sending
    /// ([`NotOffered::AuthenticationRequired`](crate::error::NotOffered::AuthenticationRequired))
    /// where it would carry `HKTAN`, never a challenge.
    #[must_use]
    pub fn without_tan(mut self) -> Self {
        self.without_tan = true;
        self
    }

    /// The account the transfers go from.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// Whether the request must not need a TAN
    /// ([`RecipientAccounts::without_tan`]).
    pub fn is_without_tan(&self) -> bool {
        self.without_tan
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for RecipientAccounts {}

impl Operation for RecipientAccounts {
    type Output = Vec<RecipientAccount>;
    const KIND: OperationKind = OperationKind::RecipientAccounts;

    /// `HKCUB` 1 for the account, without a limit, from the touchdown point
    /// of the page before. Refused before sending if the bank does not
    /// offer the transaction or the user parameter data do not permit it
    /// for the account.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkcub>()?;
        cx.permitted(&self.account, Hkcub::ID)?;
        let request =
            HkcubV1 { account: kti(&self.account, cx)?, max_entries: None, touchdown: self.touchdown.clone() };
        Ok(Plan::new(Hkcub::ID).segment(request).unattended(self.without_tan))
    }

    /// The accounts of `HICUB`; return code 3010 without the segment is an
    /// empty list, an answer with neither is
    /// [`MissingSegment`](crate::error::ProtocolError::MissingSegment). An
    /// account the library cannot represent (without IBAN or national number)
    /// is left out and the reply marked incomplete.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<RecipientAccount>, Error> {
        let answers = answer.responses::<HicubV1>()?;
        if answers.is_empty() {
            answer.states_none(HicubV1::ID)?;
        }
        let listed: Vec<RecipientDetails> = answers.into_iter().flat_map(|hicub| hicub.recipients).collect();
        let count = listed.len();
        let accounts: Vec<_> = listed.into_iter().filter_map(RecipientAccount::listed).collect();
        answer.left_out(HicubV1::ID, count.saturating_sub(accounts.len()));
        Ok(accounts)
    }
}

paged_by_touchdown!(RecipientAccounts);

/// An account the bank accepts as recipient of an [`InternalTransfer`]
/// ("Angaben zu Empfängerkonten" of `HICUB` [Messages D]).
#[derive(Clone, PartialEq, Eq)]
pub struct RecipientAccount {
    account: AccountRef,
    name: Option<String>,
    name_2: Option<String>,
    account_kind: Option<u8>,
    product_name: Option<String>,
}

impl RecipientAccount {
    fn listed(details: RecipientDetails) -> Option<Self> {
        let text = |text: &str| Some(text.trim()).filter(|text| !text.is_empty()).map(str::to_owned);
        Some(Self {
            account: standing::account(&details.account)?,
            name: details.name.as_ref().and_then(|name| text(name.as_str())),
            name_2: details.name_2.as_ref().and_then(|name| text(name.as_str())),
            account_kind: details.account_kind.and_then(|kind| u8::try_from(kind.get()).ok()),
            product_name: details.product_name.as_ref().and_then(|name| text(name.as_str())),
        })
    }

    /// The account: the document of an [`InternalTransfer`] names its IBAN
    /// and, where it names one, its BIC.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// Whose account it is ("Name 1 Empfänger"): always given for an
    /// account at the same bank.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The rest of the name or a second holder ("Name 2 Empfänger").
    pub fn second_name(&self) -> Option<&str> {
        self.name_2.as_deref()
    }

    /// The kind of account ("Kontoart"), numbered as in the user parameter
    /// data: 1 to 9 a current account, 10 to 19 a savings account, 20 to 29
    /// a time deposit, … [Formals E.3].
    pub fn account_kind(&self) -> Option<u8> {
        self.account_kind
    }

    /// What the bank calls the account ("Kontoproduktbezeichnung").
    pub fn product_name(&self) -> Option<&str> {
        self.product_name.as_deref()
    }
}

impl std::fmt::Debug for RecipientAccount {
    /// Without the names: they are the user's data.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecipientAccount")
            .field("account", &self.account)
            .field("account_kind", &self.account_kind)
            .finish_non_exhaustive()
    }
}

/// Submits a transfer to one of the accounts the bank keeps as recipients
/// for the account (`HKCUM`, "SEPA-Überweisung auf ein Empfängerkonto").
///
/// It is an order like a [`CreditTransfer`](super::CreditTransfer), with
/// two differences: the recipient must be in the list of
/// [`RecipientAccounts`], fetched before (the bank refuses any other with
/// 9210), and many banks need no TAN for it, which their parameter data
/// say. It has no execution date. The document is not read, so that the
/// recipient is in the list is the caller's to check; the convenience crate
/// `kontofux-fints-banking` does it with every submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InternalTransfer {
    account: AccountRef,
    document: SepaDocument,
    reference: Option<OrderRef>,
}

impl InternalTransfer {
    /// A transfer from `account` (`&Account` or [`AccountRef`]) as described
    /// by `document`, whose creditor account is one of
    /// [`RecipientAccounts`].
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
    /// # let document = fixtures::transfer_document(1250, "SAVINGS-2026-12");
    /// use kontofux_fints::op::InternalTransfer;
    ///
    /// let step = access.execute(&credentials, InternalTransfer::new(account, document))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(account: impl Into<AccountRef>, document: SepaDocument) -> Self {
        Self { account: account.into(), document, reference: None }
    }

    /// Gives the order the application's own reference ([`OrderRef`]), as
    /// [`CreditTransfer::with_reference`](super::CreditTransfer::with_reference).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The account to debit.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The pain.001 document.
    pub fn document(&self) -> &SepaDocument {
        &self.document
    }
}

impl sealed::Sealed for InternalTransfer {}

impl Operation for InternalTransfer {
    type Output = OrderReceipt;
    const KIND: OperationKind = OperationKind::InternalTransfer;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKCUM` 1 with the ordering account, the document's descriptor and
    /// the document unchanged; an order. Refused before sending if the bank
    /// offers no such transfer or not the list of its recipients (then the
    /// condition for a transfer cannot be met), the UPD do not permit it for
    /// the account, the document asks for an execution date or holds several
    /// transactions, or its schema is not one of `HICUMS` or, if that lists
    /// none, of `HISPAS`.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let version = cx.version::<Hkcum>()?;
        cx.version::<Hkcub>()?;
        cx.permitted(&self.account, Hkcum::ID)?;
        payment::single(&self.document, "transactions", Some(Dated::Never))?;
        let descriptor = order_schema(&self.document, cx, SepaOrder::InternalTransfer, version, Hkcum::ID)?;
        let segment =
            HkcumV1 { account: kti(&self.account, cx)?, descriptor, document: payment::document(&self.document)? };
        Ok(Plan::new(Hkcum::ID).segment(segment))
    }

    /// Answered without a data segment: the receipt names the processing
    /// reference of return code 3070, if the bank gave one.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<OrderReceipt, Error> {
        Ok(payment::receipt(answer, None))
    }
}
