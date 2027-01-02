//! The transactions not booked yet that a bank lists on request only
//! (`HKVMK` [Messages C.2.1.1.5]): asked for alone, with
//! [`Bank::pending_transactions`](crate::blocking::Bank::pending_transactions),
//! or after a statement whose answer carried none, with
//! [`Bank::transactions_with_pending`](crate::blocking::Bank::transactions_with_pending).
//!
//! The second plan wraps the plan of the statement and keeps what it read:
//! whatever becomes of the list is said beside the transactions
//! ([`PendingList`]) and never turns them into an error.

use std::fmt;

use kontofux_fints::error::{DialogFate, NotOffered, Remedy};
use kontofux_fints::feedback::{Diagnostic, Feedback, Reply, ReturnCode, Scope};
use kontofux_fints::op::{Collector, PendingTransactions, PendingTransactionsPage, Statement, StatementPage};
use kontofux_fints::sca::Step;
use kontofux_fints::state::Account;
use kontofux_fints::types::AccountRef;
use kontofux_fints_formats::Limits;

use crate::collect::StatementSteps;
use crate::error::{Error, Gap, incomplete};
use crate::pages::Pages;
use crate::plan::{Call, Need, Outcome, Plan, Request, Start, Steps, Turn, sealed};
use crate::transactions::Transactions;

/// Where the pending transactions of a [`Transactions`] come from, or why
/// they are not all the bank has.
///
/// A bank names the transactions it has not booked yet in the answer with
/// the booked ones, or in a list of its own (`HKVMK`), or not at all. **Only
/// where [`Transactions::pending_is_complete`] says so may an application
/// take a pending transaction it knows and that is missing here for gone.**
///
/// How many there are say [`Transactions::pending`] and
/// [`Transactions::pending_entries`]: none with [`PendingList::Listed`]
/// means that the bank was asked and has none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PendingList {
    /// The answer with the booked transactions carried no pending ones, and
    /// the bank was not asked for its list: the call was
    /// [`transactions`](crate::blocking::Bank::transactions).
    #[default]
    NotRequested,
    /// They came with the booked transactions, in a pending document or with
    /// that status in a camt document. The bank was not asked for its own
    /// list then: what both name would be here twice.
    ///
    /// Or the pending document names none, and
    /// [`transactions_with_pending`](crate::blocking::Bank::transactions_with_pending)
    /// did not get the list: the bank does not offer or permit it, may want
    /// a TAN for it, or refused the request for reasons of its own (its codes
    /// are [`Transactions::pending_feedback`]). The bank did say "none"
    /// then. Where it answers so and the user misses transactions,
    /// [`pending_transactions`](crate::blocking::Bank::pending_transactions)
    /// can still ask. (Of a period that ends in the past such a document says
    /// nothing and does not count.)
    ///
    /// An entry of a camt document that the bank says is for information
    /// only or for a future date is not among [`Transactions::pending`] but
    /// in [`Transactions::information`] or [`Transactions::future`]. One of
    /// the pending document without a status, or with one the reader does
    /// not know, is pending.
    InStatement,
    /// The bank was asked for its list and answered: these are all it sent,
    /// also where there are none. The specification has it send "stets
    /// sämtliche Vormerkposten des Tages" ([Messages C.2.1.1.5]): a bank may
    /// take that literally and leave out those of earlier days, or still
    /// name one it has booked today.
    Listed,
    /// The answer that names them, the one with the booked transactions or
    /// the bank's list, has gaps: what could be read is here.
    Incomplete {
        /// What is missing.
        gaps: Vec<Gap>,
    },
    /// The bank does not offer its list (or no version of it that this
    /// library implements), and the answer with the booked transactions
    /// carried none: what this bank says is all there, as with
    /// [`transactions`](crate::blocking::Bank::transactions).
    NotOffered,
    /// The bank has the list, but not for this account or not for this user
    /// (the user parameter data rule it out, or it takes more than one
    /// signature). Nothing was sent for it.
    NotPermitted,
    /// The bank has the list, but may ask for a TAN or an approval with it:
    /// it was not asked. Ask with
    /// [`pending_transactions`](crate::blocking::Bank::pending_transactions)
    /// when the user is there to answer; many banks then give it without
    /// one ([`TanNeed::Required`](crate::TanNeed::Required) covers their
    /// exemptions).
    TanRequired,
    /// The list was asked for and did not come: a refusal, a lost
    /// connection, an answer that cannot be read. Nothing of it is here.
    ///
    /// Where the statement's pending document named none, a refusal is this
    /// only if it ended the dialog, is about the login, or is for
    /// maintenance or technical reasons; any other one leaves the
    /// statement's word ([`PendingList::InStatement`]).
    Failed(PendingFailure),
}

impl PendingList {
    /// They came with the booked transactions, in an answer with `gaps`.
    pub(crate) fn in_statement(gaps: Vec<Gap>) -> Self {
        if gaps.is_empty() { Self::InStatement } else { Self::Incomplete { gaps } }
    }

    /// Adds the gaps the bank reported for the answer with the booked
    /// transactions: one it cut may lack the pending ones it carried.
    pub(crate) fn cut_in_statement(&mut self, reported: Vec<Gap>) {
        match self {
            Self::InStatement => *self = Self::in_statement(reported),
            Self::Incomplete { gaps } => gaps.extend(reported),
            _ => {}
        }
    }

    /// What the failed request `error` says about the list.
    fn failed(error: &Error) -> Self {
        match error {
            Error::NotOffered(NotOffered::Transaction { .. }) => Self::NotOffered,
            Error::NotOffered(NotOffered::NotPermitted { .. } | NotOffered::NotAllowed { .. }) => Self::NotPermitted,
            Error::NotOffered(NotOffered::AuthenticationRequired { .. }) => Self::TanRequired,
            // 9075 against `HIPINS`: the bank wants a TAN after all. The
            // access has learned it and does not ask again without one.
            Error::Rejected(rejection)
                if !rejection.dialog_ended() && rejection.feedback().contains(ReturnCode::SCA_MISSING) =>
            {
                Self::TanRequired
            }
            _ => Self::Failed(PendingFailure::of(error)),
        }
    }

    /// Whether the bank does not give the list because of the request
    /// itself, whose first answer was `error`: not offered, not permitted,
    /// only with a TAN, or refused. Not where the list may only not have
    /// come this time.
    fn withheld(&self, error: &Error) -> bool {
        matches!(self, Self::NotOffered | Self::NotPermitted | Self::TanRequired) || refused_for_itself(error)
    }
}

/// Whether the bank declined the request with an error (9xxx) that has
/// nothing to do with the user's credentials or with its own condition at
/// the moment, in an answer that kept the dialog open.
fn refused_for_itself(error: &Error) -> bool {
    let Error::Rejected(rejection) = error else { return false };
    let feedback = rejection.feedback();
    !rejection.dialog_ended()
        && error.remedy() == Remedy::CheckAccount
        && feedback.errors().next().is_some()
        && !feedback.iter().any(|item| concerns_login(item) || passes(item))
}

/// Whether a return code is about the PIN, the TAN, the signature or the
/// access rather than the request: the number ranges of the security
/// procedures [Codes B.3, B.4], and 9030 (the PIN must be unlocked first)
/// and 9040 (the submitter is not authenticated). 9370 and 9380 are both: for the request, the
/// user lacks the right to it; for the message, the TAN method is refused.
fn concerns_login(item: &Feedback) -> bool {
    match item.code().get() {
        9030 | 9040 | 3900..=3999 | 9075..=9078 | 9300..=9369 | 9390..=9399 | 9900..=9996 => true,
        9370..=9389 => item.scope() == Scope::Message,
        _ => false,
    }
}

/// Whether a return code says that the bank cannot answer at the moment:
/// maintenance (9997), technical reasons (9999) [Codes B.4].
fn passes(item: &Feedback) -> bool {
    matches!(item.code().get(), 9997 | 9999)
}

/// Why the bank's list of pending transactions did not come
/// ([`PendingList::Failed`]): the classification of the error the request
/// alone would have returned. The bank's return codes are
/// [`Transactions::pending_feedback`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFailure {
    message: String,
    dialog: DialogFate,
    remedy: Remedy,
}

impl PendingFailure {
    fn of(error: &Error) -> Self {
        Self { message: error.to_string(), dialog: error.dialog(), remedy: error.remedy() }
    }

    /// What the failure did to the dialog. Unless it is
    /// [`DialogFate::Alive`], the next call needs a new
    /// [`login`](crate::blocking::Bank::login): an application that reads
    /// several accounts checks
    /// [`is_logged_in`](crate::blocking::Bank::is_logged_in) after each, and
    /// after such a failure asks for no list any more in this session
    /// ([`transactions`](crate::blocking::Bank::transactions) for the
    /// remaining accounts), or the same answer may end every dialog.
    pub fn dialog(&self) -> DialogFate {
        self.dialog
    }

    /// What the application should do. **Look at it even though the
    /// transactions are there**: a PIN the bank refused with this request
    /// ([`Remedy::AskForPin`]) must not be sent again.
    pub fn remedy(&self) -> Remedy {
        self.remedy
    }
}

impl fmt::Display for PendingFailure {
    /// The error's text, for a log or a detail view.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The bank's list across its pages: the MT942 fragments, joined under the
/// facade's size bound and read after the last.
struct Listing {
    pages: Pages<PendingTransactions, Collector>,
    limits: Limits,
    /// The bank has answered with a page.
    begun: bool,
}

impl Listing {
    fn start(
        request: PendingTransactions,
        limits: Limits,
        max_pages: u32,
    ) -> Result<(Self, PendingTransactions), Error> {
        let (pages, first) = Pages::start(request, max_pages, Collector::new(limits.max_len))?;
        Ok((Self { pages, limits, begun: false }, first))
    }

    /// Keeps the page; the request for the next one, `None` after the last.
    fn page(&mut self, reply: Reply<PendingTransactionsPage>) -> Result<Option<PendingTransactions>, Error> {
        self.begun = true;
        self.pages.page(reply, |document, page| match page.pending {
            Some(fragment) => Ok(document.push(fragment)?),
            None => Ok(()),
        })
    }

    /// The list, read, with everything the bank said on its pages.
    fn finish(self) -> Result<Reply<Transactions>, Error> {
        let (document, said) = self.pages.finish();
        let mut listed = Transactions::read_pending(document.finish().as_ref(), &self.limits)?;
        let mut gaps = incomplete::reported(said.diagnostics());
        gaps.extend(listed.gaps());
        listed.pending_list = if gaps.is_empty() { PendingList::Listed } else { PendingList::Incomplete { gaps } };
        listed.pending_feedback = said.feedback().clone();
        Ok(said.map(|()| listed))
    }
}

/// `pending_transactions` of `account`.
pub(crate) fn pending_transactions(
    account: &Account,
    limits: &Limits,
    max_pages: u32,
) -> Result<Start<PendingTransactions>, Error> {
    let (listing, first) = Listing::start(PendingTransactions::of(account), limits.clone(), max_pages)?;
    Ok(Start::new(Need::Open, ListSteps { listing: Some(listing) }, Call::Execute(first)))
}

/// The plan of `pending_transactions`.
struct ListSteps {
    listing: Option<Listing>,
}

impl Steps<PendingTransactions> for ListSteps {
    fn answer(&mut self, reply: Reply<PendingTransactionsPage>) -> Result<Turn<PendingTransactions>, Error> {
        let listing = self.listing.as_mut().ok_or(Error::Busy)?;
        if let Some(next) = listing.page(reply)? {
            return Ok(Turn::Call(Call::Execute(next)));
        }
        Ok(Turn::Done(self.listing.take().ok_or(Error::Busy)?.finish()?))
    }

    fn gaps(&self, value: &Transactions) -> Vec<Gap> {
        value.gaps()
    }
}

impl sealed::Sealed for PendingTransactions {
    /// The pages before the challenge are gone in a new process.
    fn alone() -> Option<Plan<Self>> {
        None
    }
}

impl Request for PendingTransactions {
    type Value = Transactions;
}

/// The plan of `transactions_with_pending`: the statement, then, where its
/// answer named no pending transactions, the bank's own list.
pub(crate) struct WithPending {
    statement: StatementSteps,
    account: AccountRef,
    limits: Limits,
    max_pages: u32,
    /// The statement as read, and the list being asked for.
    asking: Option<(Reply<Transactions>, Listing)>,
}

impl WithPending {
    pub(crate) fn new(statement: StatementSteps, account: AccountRef, limits: Limits, max_pages: u32) -> Self {
        Self { statement, account, limits, max_pages, asking: None }
    }

    /// Asks for the list, never so that the bank could ask the user for a
    /// TAN.
    fn ask(&mut self, mut statement: Reply<Transactions>) -> Turn<Statement> {
        let request = PendingTransactions::of(self.account.clone()).without_tan();
        match Listing::start(request, self.limits.clone(), self.max_pages) {
            Ok((listing, first)) => {
                self.asking = Some((statement, listing));
                Turn::Call(Call::List(first))
            }
            Err(error) => {
                statement.value_mut().list_failed(PendingList::failed(&error), false, &error);
                Turn::Done(statement)
            }
        }
    }
}

impl Steps<Statement> for WithPending {
    fn answer(&mut self, reply: Reply<StatementPage>) -> Result<Turn<Statement>, Error> {
        match self.statement.answer(reply)? {
            Turn::Done(statement) if statement.value().names_none_pending() => Ok(self.ask(statement)),
            turn => Ok(turn),
        }
    }

    /// From here on the statement is read: every way out returns it.
    fn listed(
        &mut self,
        outcome: Outcome<PendingTransactionsPage, PendingTransactions>,
    ) -> Result<Turn<Statement>, Error> {
        let (mut statement, mut listing) = self.asking.take().ok_or(Error::Busy)?;
        // A list that broke off after a page is there, and not empty.
        let begun = listing.begun;
        let listed = match outcome.map_err(Error::from) {
            Ok(Step::Done(page)) => match listing.page(page) {
                Ok(Some(next)) => {
                    self.asking = Some((statement, listing));
                    return Ok(Turn::Call(Call::List(next)));
                }
                Ok(None) => listing.finish(),
                Err(error) => Err(error),
            },
            // A request without `HKTAN` gets none; dropped if it did.
            Ok(Step::Challenge(_)) => Err(Error::Cancelled),
            Err(error) => Err(error),
        };
        match listed {
            Ok(listed) => {
                // What went wrong beside the list; its gaps are the list's.
                for diagnostic in listed.diagnostics() {
                    if !matches!(diagnostic, Diagnostic::Incomplete(_)) {
                        statement.push_diagnostic(diagnostic.clone());
                    }
                }
                statement.value_mut().add_listed(listed.into_value(), self.limits.max_diagnostics);
            }
            Err(error) => {
                let list = PendingList::failed(&error);
                let none_stands = !begun && list.withheld(&error);
                statement.value_mut().list_failed(list, none_stands, &error);
            }
        }
        Ok(Turn::Done(statement))
    }

    fn gaps(&self, value: &Transactions) -> Vec<Gap> {
        value.statement_gaps()
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::feedback::FeedbackSet;
    use kontofux_fints::op::{Booked, Payload, PayloadFormat};
    use kontofux_fints::state::AccessState;
    use kontofux_fints::store::Kind;
    use kontofux_fints::types::{Date, Iban};

    use super::*;
    use crate::period::Period;

    const BOOKED: &[u8] = b":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
        :61:2611171117D0,50NTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";
    const LISTED: &[u8] = b"\r\n:20:STARTDISPE\r\n:25:12345678/1\r\n:28C:0\r\n:34F:EURD0,00\r\n\
        :13D:2611181000+0100\r\n:99:X\r\n:61:2611181118D2,00NTRFNONREF\r\n-";

    /// An MT942 without entries.
    const NONE: &[u8] = b"\r\n:20:STARTDISPE\r\n:25:12345678/1\r\n:28C:0\r\n:34F:EUR0,\r\n:13D:2611181000+0100\r\n-";

    /// The plan after the statement was read and the list asked for.
    fn asking() -> WithPending {
        asking_after(None)
    }

    /// [`asking`], the statement with this pending document.
    fn asking_after(pending: Option<&[u8]>) -> WithPending {
        let account = AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None);
        let limits = Limits::default();
        let today = Date::new(2026, 11, 18).unwrap();
        let bounds = (today, 3, &limits);
        let (statement, _) =
            crate::collect::statement(&AccessState::new(), bounds, account.clone(), Period::all()).unwrap();
        let mut plan = WithPending::new(statement, account, limits.clone(), 3);
        let booked = Booked::Fragment(Payload::new(PayloadFormat::Mt940, BOOKED.to_vec()));
        let pending = pending.map(|bytes| Payload::new(PayloadFormat::Mt942, bytes.to_vec()));
        let asked = plan.answer(Reply::new(StatementPage::new(Some(booked), pending)));
        let Ok(Turn::Call(Call::List(request))) = asked else { panic!("the list is asked for") };
        assert!(request.is_without_tan(), "never so that the bank could ask the user");
        plan
    }

    fn page() -> Reply<PendingTransactionsPage> {
        let list = Payload::new(PayloadFormat::Mt942, LISTED.to_vec());
        Reply::new(PendingTransactionsPage::new(Some(list)))
    }

    #[test]
    fn what_went_wrong_beside_the_list_is_said_on_the_reply() {
        // The record could not be written after the list: the reply of the
        // statement was before that and does not know it.
        let mut answer = page();
        answer.push_diagnostic(Diagnostic::NotSaved(Kind::Io));

        let Ok(Turn::Done(reply)) = asking().listed(Ok(Step::Done(answer))) else { panic!("done") };

        assert_eq!(reply.diagnostics(), [Diagnostic::NotSaved(Kind::Io)]);
        assert_eq!((reply.value().pending().count(), reply.value().pending_list()), (1, &PendingList::Listed));
        assert_eq!(reply.value().diagnostics().len(), 1, "the unknown field of the list is noted");
    }

    #[test]
    fn a_page_that_repeats_its_point_ends_the_list_and_keeps_the_statement() {
        let point = || kontofux_fints::types::Touchdown::new("T1").ok();
        let mut plan = asking();
        let first = plan.listed(Ok(Step::Done(page().with_touchdown(point()))));
        assert!(matches!(first, Ok(Turn::Call(Call::List(_)))));

        let Ok(Turn::Done(reply)) = plan.listed(Ok(Step::Done(page().with_touchdown(point())))) else { panic!("done") };

        assert!(matches!(reply.value().pending_list(), PendingList::Failed(_)));
        assert_eq!((reply.value().booked().count(), reply.value().pending().count()), (1, 0));
    }

    /// The bank's answer that declines the request with `codes`, as return
    /// code and whether it is about the message (or the request's segment).
    fn declined(codes: &[(u16, bool)]) -> kontofux_fints::Error {
        let mut feedback = FeedbackSet::new();
        for (code, message) in codes {
            let scope = if *message { Scope::Message } else { Scope::Segment { number: 3 } };
            feedback.push(Feedback::new(ReturnCode::new(*code).unwrap(), scope, "text"));
        }
        kontofux_fints::Error::Rejected(kontofux_fints::feedback::Rejection::new(feedback, Vec::new()))
    }

    #[test]
    fn a_refusal_of_the_request_leaves_a_none_of_the_statement_and_one_about_the_login_does_not() {
        let (message, request) = (true, false);
        let after = |pending, codes: &[(u16, bool)]| {
            let Ok(Turn::Done(reply)) = asking_after(pending).listed(Err(declined(codes))) else { panic!("done") };
            reply.into_value()
        };
        // 9380 for the request: the user lacks the right to it.
        for code in [9010, 9210, 9400, 9380, 9998] {
            let codes = [(9050, message), (code, request)];
            let stands = after(Some(NONE), &codes);
            assert_eq!(stands.pending_list(), &PendingList::InStatement, "{code}");
            assert!(stands.pending_is_complete() && stands.pending_feedback().contains(ReturnCode::new(code).unwrap()));
            // Without the statement's word there is nothing that stands.
            assert!(matches!(after(None, &codes).pending_list(), PendingList::Failed(_)), "{code}");
        }
        // About PIN, TAN, signature or access; the TAN method (9380 for the
        // message); the bank's condition; and a refusal without any error.
        let login = [(9340, request), (9391, request), (9942, request), (9955, request), (9380, message)];
        let others = [(9030, request), (9040, request), (9997, request), (9999, request)];
        for code in login.into_iter().chain(others).chain([(3938, message), (3916, message), (9997, message)]) {
            // Alone, and beside a refusal that would leave the "none".
            for codes in [vec![code], vec![(9210, request), code]] {
                let failed = after(Some(NONE), &codes);
                assert!(matches!(failed.pending_list(), PendingList::Failed(_)), "{codes:?}");
            }
        }
        assert!(matches!(after(Some(NONE), &[(3010, request)]).pending_list(), PendingList::Failed(_)));
    }

    #[test]
    fn a_list_that_broke_off_after_a_page_is_not_none() {
        // The first page had items: neither a refusal nor a demand for a TAN
        // on the second makes the statement right.
        for (code, expected_failed) in [(9210, true), (9075, false)] {
            let point = kontofux_fints::types::Touchdown::new("T1").ok();
            let mut plan = asking_after(Some(NONE));
            assert!(matches!(plan.listed(Ok(Step::Done(page().with_touchdown(point)))), Ok(Turn::Call(Call::List(_)))));

            let Ok(Turn::Done(reply)) = plan.listed(Err(declined(&[(code, false)]))) else { panic!("done") };

            let list = reply.value().pending_list();
            assert_eq!(matches!(list, PendingList::Failed(_)), expected_failed, "{list:?}");
            assert_eq!(*list == PendingList::TanRequired, !expected_failed, "{list:?}");
            assert!(!reply.value().pending_is_complete());
        }
    }

    #[test]
    fn an_error_is_said_as_what_it_means_for_the_list() {
        use kontofux_fints::feedback::Rejection;
        use kontofux_fints::types::SegmentId;
        let segment = SegmentId::from_static("HKVMK");
        let listed = |error: NotOffered| PendingList::failed(&Error::NotOffered(error));
        assert_eq!(listed(NotOffered::Transaction { segment }), PendingList::NotOffered);
        assert_eq!(listed(NotOffered::NotPermitted { segment }), PendingList::NotPermitted);
        assert_eq!(listed(NotOffered::NotAllowed { segment, what: "two signatures" }), PendingList::NotPermitted);
        assert_eq!(listed(NotOffered::AuthenticationRequired { segment }), PendingList::TanRequired);
        let rejected = |code: ReturnCode| {
            let mut feedback = FeedbackSet::new();
            feedback.push(Feedback::new(code, Scope::Segment { number: 3 }, "text"));
            PendingList::failed(&Error::Rejected(Rejection::new(feedback, Vec::new())))
        };
        assert_eq!(rejected(ReturnCode::SCA_MISSING), PendingList::TanRequired);
        let PendingList::Failed(failure) = rejected(ReturnCode::new(9210).unwrap()) else { panic!("a refusal") };
        assert_eq!((failure.dialog(), failure.remedy()), (DialogFate::Alive, Remedy::CheckAccount));
    }

    #[test]
    fn the_transactions_are_plain_data_with_the_state_of_the_list() {
        fn plain<T: Clone + Eq + Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe>() {}
        plain::<Transactions>();
    }

    #[test]
    fn only_an_answer_without_gaps_up_to_today_is_complete() {
        let gaps = || vec![Gap::CutWithoutContinuation];
        let day = Date::new(2026, 11, 1).unwrap();
        let complete = |pending_list: PendingList, period| {
            Transactions { pending_list, period, ..Transactions::default() }.pending_is_complete()
        };
        for list in [PendingList::InStatement, PendingList::Listed] {
            assert!(complete(list.clone(), Period::all()) && complete(list.clone(), Period::since(day)));
            assert!(!complete(list.clone(), Period::between(day, day)));
            assert!(!complete(list, Period::through(day, day)));
        }
        let failed = PendingList::failed(&Error::Cancelled);
        let unknown = [PendingList::NotRequested, PendingList::NotOffered, PendingList::NotPermitted];
        for list in unknown.into_iter().chain([PendingList::TanRequired, failed, PendingList::in_statement(gaps())]) {
            assert!(!complete(list.clone(), Period::all()), "{list:?}");
        }
    }
}
