//! Paged operations.

use super::{Access, Store, Transport};
use crate::dialog::Paged;
use crate::error::Error;
use crate::feedback::Reply;
use crate::op::PageCursor;
use crate::sca::{Resume, Step};
use crate::security::Credentials;
use crate::store::MemoryStore;

/// A paged operation in progress. Created by [`Access::pages`].
///
/// There is no `Stream` implementation: `Stream` is not in the standard
/// library, and this crate has no public dependency on a futures crate. Call
/// [`Pages::next`] in a loop.
///
/// The pages end when the bank reported no further data, and after the
/// first error: an error is yielded once and never repeated, so a loop over
/// the pages always terminates. Asking for the next page while a challenge
/// is unanswered yields [`Error::Busy`] once; the answer
/// ([`Pages::resume`]) still continues the pages.
///
/// After an error that left the dialog open (a request that was not
/// sent), continue with a new [`Access::pages`] from
/// [`Paged::continue_from`] and the touchdown point of the last reply.
pub struct Pages<'a, T, O: Paged, S = MemoryStore> {
    pub(super) access: &'a mut Access<T, S>,
    pub(super) credentials: &'a Credentials,
    pub(super) cursor: PageCursor<O>,
}

impl<T: Transport, O: Paged, S: Store> Pages<'_, T, O, S> {
    /// Requests the next page. `None` when the bank reported no further
    /// data, and after the first error.
    ///
    /// A challenge can occur on any page (banks ask for a TAN for older
    /// transactions): answer it with [`Pages::resume`], then go on.
    pub async fn next(&mut self) -> Option<Result<Step<Reply<O::Output>, O>, Error>> {
        let op = match self.cursor.next_request()? {
            Ok(op) => op,
            Err(error) => return Some(Err(error)),
        };
        let result = self.access.execute(self.credentials, op).await;
        self.cursor.record(&result);
        Some(result)
    }

    /// Answers the challenge a page ended in and returns that page.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] for a challenge that is not the one these pages wait for; the errors of the
    /// exchange otherwise, as for [`Access::resume`].
    pub async fn resume(&mut self, resume: Resume<O>) -> Result<Step<Reply<O::Output>, O>, Error> {
        let result = self.access.resume(self.credentials, resume).await;
        self.cursor.record(&result);
        result
    }
}
