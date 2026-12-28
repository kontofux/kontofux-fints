//! A call that spans the pages of one request [Formals B.6.3]: the
//! requests from one touchdown point to the next within the access's bound
//! on requests, what the pages brought, and everything the bank said on
//! them. Statements, depot statements, document lists and listings of
//! orders all collect their pages with it.

use kontofux_fints::feedback::Reply;
use kontofux_fints::limits::{LimitExceeded, LimitKind};
use kontofux_fints::op::{PageCursor, Paged};

use crate::error::Error;
use crate::plan::{Call, Need, Request, Start, Steps, Turn};

/// The pages of one call so far: the cursor, what the pages brought (`T`)
/// and everything the bank said on them.
pub(crate) struct Pages<O: Paged, T> {
    cursor: PageCursor<O>,
    gathered: T,
    said: Option<Reply<()>>,
}

impl<O: Paged, T> Pages<O, T> {
    /// A call for `request` that gathers into `gathered`, with the request
    /// for its first page.
    ///
    /// # Errors
    ///
    /// The page limit when `max_pages` allows no request at all; nothing is
    /// sent.
    pub(crate) fn start(request: O, max_pages: u32, gathered: T) -> Result<(Self, O), Error> {
        let mut cursor = PageCursor::new(request, max_pages);
        let none = || Error::Limit(LimitExceeded::new(LimitKind::Pages, max_pages.into()));
        let first = next(&mut cursor)?.ok_or_else(none)?;
        Ok((Self { cursor, gathered, said: None }, first))
    }

    /// Keeps one page with `take` and returns the request for the next one,
    /// or `None` after the last page.
    ///
    /// # Errors
    ///
    /// What `take` refuses; the page limit when the bank cut the answer once
    /// more than the access allows.
    pub(crate) fn page(
        &mut self,
        reply: Reply<O::Output>,
        take: impl FnOnce(&mut T, O::Output) -> Result<(), Error>,
    ) -> Result<Option<O>, Error> {
        self.cursor.record_page(&reply);
        let mut taken = Ok(());
        let said = reply.map(|value| taken = take(&mut self.gathered, value));
        taken?;
        self.keep(said.with_touchdown(None));
        next(&mut self.cursor)
    }

    /// What the pages brought, and everything the bank said on them.
    pub(crate) fn finish(self) -> (T, Reply<()>) {
        (self.gathered, self.said.unwrap_or_else(|| Reply::new(())))
    }

    /// Adds what the bank said on a page to what it said before: every
    /// return code, deviation, diagnostic and message in the order of the
    /// pages; the compatibility rules of the latest page.
    fn keep(&mut self, page: Reply<()>) {
        match &mut self.said {
            Some(said) => said.append(page),
            None => self.said = Some(page),
        }
    }
}

/// The cursor's next request: `None` after the last page.
fn next<O: Paged>(cursor: &mut PageCursor<O>) -> Result<Option<O>, Error> {
    cursor.next_request().transpose().map_err(Error::from)
}

/// What makes the items of all pages into the call's value.
type Finish<T, V> = Box<dyn FnOnce(Vec<T>) -> V + Send>;

/// The plan of a listing: the items of all pages in one list, made into
/// the call's value at the end.
pub(crate) struct List<O: Paged + Request, T> {
    pages: Option<Pages<O, Vec<T>>>,
    finish: Option<Finish<T, O::Value>>,
}

impl<O, T> List<O, T>
where
    O: Paged<Output = Vec<T>> + Request<Value = Vec<T>>,
    T: Send + 'static,
{
    /// The call that lists what `request` asks for in the open dialog, at
    /// most `max_pages` requests.
    ///
    /// # Errors
    ///
    /// The page limit when it allows no request; nothing is sent.
    pub(crate) fn start(request: O, max_pages: u32) -> Result<Start<O>, Error> {
        Self::start_with(request, max_pages, |items| items)
    }
}

impl<O, T> List<O, T>
where
    O: Paged<Output = Vec<T>> + Request,
    T: Send + 'static,
{
    /// As [`List::start`], the items made into the value with `finish`.
    ///
    /// # Errors
    ///
    /// As [`List::start`].
    pub(crate) fn start_with(
        request: O,
        max_pages: u32,
        finish: impl FnOnce(Vec<T>) -> O::Value + Send + 'static,
    ) -> Result<Start<O>, Error> {
        let (pages, first) = Pages::start(request, max_pages, Vec::new())?;
        Ok(Start::new(Need::Open, Self { pages: Some(pages), finish: Some(Box::new(finish)) }, Call::Execute(first)))
    }
}

impl<O, T> Steps<O> for List<O, T>
where
    O: Paged<Output = Vec<T>> + Request,
    T: Send + 'static,
{
    fn answer(&mut self, reply: Reply<Vec<T>>) -> Result<Turn<O>, Error> {
        let pages = self.pages.as_mut().ok_or(Error::Busy)?;
        let take = |items: &mut Vec<T>, page: Vec<T>| {
            items.extend(page);
            Ok(())
        };
        if let Some(next) = pages.page(reply, take)? {
            return Ok(Turn::Call(Call::Execute(next)));
        }
        let (items, said) = self.pages.take().ok_or(Error::Busy)?.finish();
        let finish = self.finish.take().ok_or(Error::Busy)?;
        Ok(Turn::Done(said.map(|()| finish(items))))
    }
}

/// Listings of held orders: each with what it pays read from its document
/// (`crate::listed`).
impl Request for kontofux_fints::op::StandingOrders {
    type Value = Vec<crate::listed::Listed<kontofux_fints::op::StandingOrder>>;
}

impl crate::plan::sealed::Sealed for kontofux_fints::op::StandingOrders {
    fn alone() -> Option<crate::plan::Plan<Self>> {
        None
    }
}

impl Request for kontofux_fints::op::ScheduledTransfers {
    type Value = Vec<crate::listed::Listed<kontofux_fints::op::PendingTransfer>>;
}

impl crate::plan::sealed::Sealed for kontofux_fints::op::ScheduledTransfers {
    fn alone() -> Option<crate::plan::Plan<Self>> {
        None
    }
}

/// Declares paged operations whose facade value is the list of the items of
/// all pages ([`List`]). After a restart such a call is not continued: the
/// pages before the challenge are gone.
macro_rules! listing {
    ($($op:ty),+ $(,)?) => {
        $(
            impl $crate::plan::sealed::Sealed for $op {
                fn alone() -> Option<$crate::plan::Plan<Self>> {
                    None
                }
            }

            impl $crate::plan::Request for $op {
                type Value = <$op as kontofux_fints::op::Operation>::Output;
            }
        )+
    };
}

listing!(
    kontofux_fints::op::Accounts,
    kontofux_fints::op::RecipientAccounts,
    kontofux_fints::op::StatementOverview,
    kontofux_fints::op::ScheduledDebits,
    kontofux_fints::op::DebitBatches,
    kontofux_fints::op::ReturnableDebits,
    kontofux_fints::op::TrustedPayees,
    kontofux_fints::op::ExemptionOrders,
    kontofux_fints::op::SecuritiesOrders,
);
