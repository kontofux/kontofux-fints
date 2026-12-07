//! The bookkeeping of a paged operation (Formals B.6.3): which request
//! comes next and when to stop. The `Pages` types of both drivers use it,
//! and so can a caller that spreads the pages of one operation over calls
//! of its own.

use crate::dialog::Paged;
use crate::error::{Error, ProtocolError};
use crate::feedback::Reply;
use crate::limits::{LimitExceeded, LimitKind};
use crate::sca::Step;
use crate::types::Touchdown;

/// Where a paged operation stands.
#[derive(Debug)]
enum Cursor {
    Start,
    Next(Touchdown),
    Suspended,
    /// The bank returned the touchdown point it was just asked with.
    Repeated,
    Finished,
}

/// The bookkeeping of a paged operation: which request comes next and when
/// to stop.
///
/// Ask for a request with [`PageCursor::next_request`], send it, and record
/// what came back with [`PageCursor::record`] (or
/// [`PageCursor::record_page`] for a page in hand). The cursor follows the
/// touchdown points of the replies and counts every request it hands out
/// against `max_pages`, usually
/// [`Limits::max_pages`](crate::limits::Limits::max_pages).
#[derive(Debug)]
pub struct PageCursor<O: Paged> {
    op: O,
    cursor: Cursor,
    /// The touchdown point of the last request.
    last: Option<Touchdown>,
    sent: u32,
    max_pages: u32,
}

impl<O: Paged> PageCursor<O> {
    /// The cursor for `op`, which hands out at most `max_pages` requests.
    pub fn new(op: O, max_pages: u32) -> Self {
        Self { op, cursor: Cursor::Start, last: None, sent: 0, max_pages }
    }

    /// The next request to send: `op` itself first, then `op` continued
    /// from the touchdown point of the last page.
    ///
    /// `None` when the bank reported no further data, and after any error:
    /// an error is reported once, never again. An error when a challenge is
    /// unanswered ([`Error::Busy`]) or the page limit is reached
    /// ([`Error::Limit`] with [`LimitKind::Pages`]); nothing is to be sent
    /// in either case. Only the result of a resumed challenge
    /// ([`PageCursor::record`]) starts the cursor again.
    pub fn next_request(&mut self) -> Option<Result<O, Error>> {
        let op = match std::mem::replace(&mut self.cursor, Cursor::Finished) {
            Cursor::Start => self.op.clone(),
            Cursor::Next(touchdown) => {
                self.last = Some(touchdown.clone());
                self.op.continue_from(touchdown)
            }
            Cursor::Suspended => return Some(Err(Error::Busy)),
            Cursor::Repeated => return Some(Err(Error::Protocol(ProtocolError::RepeatedTouchdown))),
            Cursor::Finished => return None,
        };
        match self.sent.checked_add(1).filter(|next| *next <= self.max_pages) {
            Some(next) => self.sent = next,
            None => return Some(Err(Error::Limit(LimitExceeded::new(LimitKind::Pages, u64::from(self.max_pages))))),
        }
        Some(Ok(op))
    }

    /// Records the result of a request or of a resumed challenge.
    pub fn record(&mut self, result: &Result<Step<Reply<O::Output>, O>, Error>) {
        match result {
            Ok(Step::Done(reply)) => self.record_page(reply),
            Ok(Step::Challenge(_)) => self.cursor = Cursor::Suspended,
            Err(_) => self.cursor = Cursor::Finished,
        }
    }

    /// Records a page that arrived: the next request continues from its
    /// touchdown point, if it has one. The point the request was sent with,
    /// returned again, would ask for the same page until the page limit:
    /// the next request is [`ProtocolError::RepeatedTouchdown`] instead.
    pub fn record_page(&mut self, reply: &Reply<O::Output>) {
        self.cursor = match reply.touchdown.clone() {
            Some(touchdown) if self.last.as_ref() == Some(&touchdown) => Cursor::Repeated,
            Some(touchdown) => Cursor::Next(touchdown),
            None => Cursor::Finished,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::{Statement, StatementPage};

    fn page(touchdown: &str) -> Reply<StatementPage> {
        let mut reply = Reply::new(StatementPage::new(None, None));
        reply.touchdown = Some(Touchdown::from_wire(touchdown.to_owned()));
        reply
    }

    #[test]
    fn a_touchdown_point_returned_again_ends_the_pages_with_an_error() {
        // [Formals B.6.3] the point continues after what was delivered; the
        // same point again would ask for the same page until the limit.
        let iban = crate::types::Iban::parse("DE89 3704 0044 0532 0130 00").unwrap();
        let mut cursor = PageCursor::new(Statement::of(crate::types::AccountRef::sepa(iban, None)), 10);
        assert!(matches!(cursor.next_request(), Some(Ok(_))));
        cursor.record_page(&page("A"));
        assert!(matches!(cursor.next_request(), Some(Ok(_))));
        cursor.record_page(&page("A"));

        assert!(matches!(cursor.next_request(), Some(Err(Error::Protocol(ProtocolError::RepeatedTouchdown)))));
        assert!(cursor.next_request().is_none());
    }
}
