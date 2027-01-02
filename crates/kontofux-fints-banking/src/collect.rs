//! A statement across its pages: the bank may cut its answer at touchdown
//! points [Formals B.6.3] and ask for a TAN on any page. The plan keeps what
//! the pages brought until the last page, then reads it into
//! [`Transactions`].

use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{Statement, StatementCollector, StatementFormat, StatementPage};
use kontofux_fints::state::{AccessState, Account};
use kontofux_fints::types::{AccountRef, Date};
use kontofux_fints_formats::{Limits, bridge};

use crate::error::{Error, Gap, incomplete};
use crate::pages::Pages;
use crate::pending::{PendingList, WithPending};
use crate::period::Period;
use crate::plan::{Call, Need, Plan, Request, Start, Steps, Turn, sealed};
use crate::transactions::Transactions;

/// The plan of `transactions`, and the first part of
/// `transactions_with_pending`.
pub(crate) struct StatementSteps {
    pages: Option<Pages<Statement, StatementCollector>>,
    limits: Limits,
    period: Period,
    /// The period ends before today.
    past: bool,
    /// The retention period moved the start the application asked for.
    shortened: bool,
}

/// The statement of `account` in `period`, today being `today`: within the
/// bank's retention period, in the format the bank offers (camt preferred).
pub(crate) fn statement(
    state: &AccessState,
    (today, max_pages, limits): (Date, u32, &Limits),
    account: AccountRef,
    period: Period,
) -> Result<(StatementSteps, Statement), Error> {
    // Within the bank's retention period, open-ended unless the end is in
    // the past or named on purpose.
    let asked = period.from();
    let period = period.within(today, retention_days(state));
    let shortened = asked.is_some_and(|asked| period.from().is_some_and(|from| from > asked));
    let past = period.to().is_some_and(|to| to < today);
    let request = statement_request(account, period);
    let collector = StatementCollector::new(limits.max_len);
    let (pages, first) = Pages::start(request, max_pages, collector)?;
    Ok((StatementSteps { pages: Some(pages), limits: limits.clone(), period, past, shortened }, first))
}

/// `transactions` of `account` in `period`.
pub(crate) fn transactions(
    state: &AccessState,
    bounds: (Date, u32, &Limits),
    account: &Account,
    period: Period,
) -> Result<Start<Statement>, Error> {
    let (plan, first) = statement(state, bounds, account.reference().clone(), period)?;
    Ok(Start::new(Need::Open, plan, Call::Execute(first)))
}

/// `transactions_with_pending` of `account` in `period`: as
/// [`transactions`], then the bank's list of pending transactions where the
/// statement carried none.
pub(crate) fn transactions_with_pending(
    state: &AccessState,
    bounds: (Date, u32, &Limits),
    account: &Account,
    period: Period,
) -> Result<Start<Statement>, Error> {
    let (plan, first) = statement(state, bounds, account.reference().clone(), period)?;
    let (_, max_pages, limits) = bounds;
    let plan = WithPending::new(plan, account.reference().clone(), limits.clone(), max_pages);
    Ok(Start::new(Need::Open, plan, Call::Execute(first)))
}

impl Steps<Statement> for StatementSteps {
    /// Keeps the page and asks for the next one while the bank returns a
    /// touchdown point; reads the collected documents after the last.
    fn answer(&mut self, reply: Reply<StatementPage>) -> Result<Turn<Statement>, Error> {
        let pages = self.pages.as_mut().ok_or(Error::Busy)?;
        let take = |documents: &mut StatementCollector, page| documents.push(page).map_err(Error::from);
        if let Some(next) = pages.page(reply, take)? {
            return Ok(Turn::Call(Call::Execute(next)));
        }
        let (documents, said) = self.pages.take().ok_or(Error::Busy)?.finish();
        let mut transactions = Transactions::read(documents.finish(), &self.limits)?;
        transactions.pending_list.cut_in_statement(incomplete::reported(said.diagnostics()));
        // "Nicht gebuchte Umsätze können nicht auftreten, wenn der …
        // Zeitraum in der Vergangenheit liegt" [Messages D]: that there are
        // none in such an answer says nothing about today.
        if self.past && transactions.pending_entries().next().is_none() {
            transactions.pending_list = PendingList::NotRequested;
        }
        transactions.period = self.period;
        transactions.shortened = self.shortened;
        Ok(Turn::Done(said.map(|()| transactions)))
    }

    fn gaps(&self, value: &Transactions) -> Vec<Gap> {
        value.gaps()
    }
}

impl sealed::Sealed for Statement {
    /// The pages before the challenge are gone in a new process.
    fn alone() -> Option<Plan<Self>> {
        None
    }
}

impl Request for Statement {
    type Value = Transactions;
}

/// How many days back the bank keeps the transactions the facade asks for:
/// camt where offered (the facade prefers it), MT940 otherwise.
fn retention_days(state: &AccessState) -> Option<u16> {
    let capabilities = state.capabilities();
    let format = match capabilities.statement_formats().contains(&StatementFormat::Camt) {
        true => StatementFormat::Camt,
        false => StatementFormat::Mt940,
    };
    capabilities.statement_retention_days(format)
}

/// The request for the statements of `account` in `period`. camt is
/// preferred where the bank offers both formats: it carries the SEPA fields
/// as fields, where MT940 squeezes them into text. The request names the
/// camt.052 versions the formats crate reads [Messages C.2.3.1.1.1].
fn statement_request(account: AccountRef, period: Period) -> Statement {
    let mut request = Statement::of(account).prefer(StatementFormat::Camt).camt_schemas(bridge::statement_schemas());
    if let Some(from) = period.from() {
        request = request.since(from);
    }
    if let Some(to) = period.to() {
        request = request.until(to);
    }
    request
}

#[cfg(test)]
mod tests {
    use kontofux_fints::feedback::{Feedback, FeedbackSet, ReturnCode, Scope};
    use kontofux_fints::limits::LimitKind;
    use kontofux_fints::op::{Booked, Payload, PayloadFormat};
    use kontofux_fints::types::{Iban, Touchdown};

    use super::*;

    const DOCUMENT: &str = ":20:STARTUMSE\r\n:25:12345678/1\r\n:28C:1\r\n:60F:C261117EUR1,00\r\n\
        :61:2611171117D0,50NTRFNONREF\r\n:62F:C261118EUR0,50\r\n-";

    fn account() -> AccountRef {
        AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None)
    }

    fn plan(max_pages: u32) -> (StatementSteps, Statement) {
        let collector = StatementCollector::new(1 << 16);
        let (pages, first) = Pages::start(Statement::of(account()), max_pages, collector).unwrap();
        (
            StatementSteps {
                pages: Some(pages),
                limits: Limits::default(),
                period: Period::all(),
                past: false,
                shortened: false,
            },
            first,
        )
    }

    fn page(text: &str, touchdown: Option<&str>, code: u16) -> Reply<StatementPage> {
        let fragment = Payload::new(PayloadFormat::Mt940, text.as_bytes().to_vec());
        let mut feedback = FeedbackSet::new();
        feedback.push(Feedback::new(ReturnCode::new(code).unwrap(), Scope::Segment { number: 3 }, "page"));
        Reply::new(StatementPage::new(Some(Booked::Fragment(fragment)), None))
            .with_feedback(feedback)
            .with_touchdown(touchdown.map(|point| Touchdown::new(point).unwrap()))
    }

    #[test]
    fn the_pages_are_read_as_one_statement_with_what_every_page_said() {
        let (first, second) = DOCUMENT.split_at(40);
        let (mut plan, request) = plan(2);
        assert!(request.touchdown().is_none(), "the first page is requested from the start");

        let Ok(Turn::Call(Call::Execute(next))) = plan.answer(page(first, Some("T1"), 3040)) else { panic!("next") };
        assert_eq!(next.touchdown().map(Touchdown::as_str), Some("T1"));
        let Ok(Turn::Done(reply)) = plan.answer(page(second, None, 20)) else { panic!("done") };

        assert_eq!(reply.value().booked().count(), 1, "the record cut between the pages is whole");
        let codes: Vec<_> = reply.feedback().iter().map(|feedback| feedback.code().get()).collect();
        assert_eq!(codes, [3040, 20]);
        assert!(reply.touchdown().is_none());
    }

    #[test]
    fn one_cut_more_than_the_access_allows_is_its_page_limit() {
        let (mut plan, _) = plan(1);
        let error = plan.answer(page(DOCUMENT, Some("T1"), 3040)).err().unwrap();
        assert!(matches!(&error, Error::Limit(limit) if limit.kind() == LimitKind::Pages), "{error:?}");
    }

    #[test]
    fn a_period_becomes_a_statement_request_that_prefers_camt() {
        let (from, to) = (Date::new(2026, 1, 1).unwrap(), Date::new(2026, 3, 31).unwrap());
        let request = statement_request(account(), Period::between(from, to));
        assert_eq!(request.period(), (Some(from), Some(to)));
        assert_eq!(request.preferred_format(), Some(StatementFormat::Camt));
        let named: Vec<_> = request.accepted_camt_schemas().iter().map(|schema| schema.as_str()).collect();
        assert_eq!(
            named,
            ["urn:iso:std:iso:20022:tech:xsd:camt.052.001.08", "urn:iso:std:iso:20022:tech:xsd:camt.052.001.02"],
        );
        assert_eq!(statement_request(account(), Period::all()).period(), (None, None));
        assert_eq!(statement_request(account(), Period::through(from, to)).period(), (Some(from), Some(to)));
    }
}
