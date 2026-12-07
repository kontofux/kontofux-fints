//! One interface over both drivers, so that every contract is checked
//! against `blocking::Access` and `client::Access` with one test body.
//!
//! Each method forwards to the method of the same name and signature of the
//! driver, unchanged; for the async driver through the testkit's runtime-free
//! `block_on`. Nothing here adds behaviour: a test written against [`Driver`]
//! uses the public API exactly as an application does.

use kontofux_fints::blocking::DialogState;
use kontofux_fints::cancel::CancelToken;
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{Login, Operation, Paged, SyncSummary, Synchronize, TanMedia, TanMedium};
use kontofux_fints::outcome::{DamagedChallenge, Intent, IntentId};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{AnyChallenge, Resume, Step};
use kontofux_fints::state::{AccessState, SetupError};
use kontofux_fints::store;
use kontofux_fints::types::{TanMediumName, TanMethodId};
use kontofux_fints::{Error, blocking, client};
use kontofux_fints_testkit::executor::block_on;

/// The result of a call that may need the user.
pub type Stepped<T, O> = Result<Step<T, O>, Error>;

/// The public API of an access, as both drivers have it.
pub trait Driver {
    /// The page cursor of the driver.
    type Pages<'a, O: Paged>
    where
        Self: 'a;

    fn state(&self) -> &AccessState;
    fn dialog_state(&self) -> DialogState;
    fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), SetupError>;
    fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), SetupError>;
    fn refresh_parameters(&mut self);
    fn orders_in_doubt(&self) -> &[Intent];
    fn accepted_orders(&self) -> &[Intent];
    fn pending_challenge(&self) -> Option<AnyChallenge>;
    fn damaged_challenge(&self) -> Option<&DamagedChallenge>;
    fn unsaved(&self) -> Option<&store::Error>;
    fn set_cancel_token(&mut self, token: CancelToken);

    fn save(&mut self) -> Result<(), Error>;
    fn resolve(&mut self, id: IntentId) -> Result<bool, Error>;
    fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error>;
    fn discard_challenge(&mut self) -> Result<bool, Error>;

    fn fetch_bank_parameters(&mut self) -> Result<Reply<()>, Error>;
    fn synchronize(&mut self, credentials: &Credentials) -> Stepped<Reply<SyncSummary>, Synchronize>;
    fn list_tan_media(&mut self, credentials: &Credentials) -> Stepped<Reply<Vec<TanMedium>>, TanMedia>;
    fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O>;
    fn open(&mut self, credentials: &Credentials) -> Stepped<Reply<()>, Login>;
    fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O>;
    fn resume<O: Operation>(&mut self, credentials: &Credentials, resume: Resume<O>) -> Stepped<Reply<O::Output>, O>;
    fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error>;

    fn pages<'a, O: Paged>(&'a mut self, credentials: &'a Credentials, op: O) -> Self::Pages<'a, O>;
    fn next_page<O: Paged>(pages: &mut Self::Pages<'_, O>) -> Option<Stepped<Reply<O::Output>, O>>;
    fn resume_page<O: Paged>(pages: &mut Self::Pages<'_, O>, resume: Resume<O>) -> Stepped<Reply<O::Output>, O>;
}

impl<T: blocking::Transport, S: blocking::Store> Driver for blocking::Access<T, S> {
    type Pages<'a, O: Paged>
        = blocking::Pages<'a, T, O, S>
    where
        Self: 'a;

    fn state(&self) -> &AccessState {
        self.state()
    }
    fn dialog_state(&self) -> DialogState {
        self.dialog_state()
    }
    fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), SetupError> {
        self.select_tan_method(id)
    }
    fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), SetupError> {
        self.select_tan_medium(name)
    }
    fn refresh_parameters(&mut self) {
        self.refresh_parameters()
    }
    fn orders_in_doubt(&self) -> &[Intent] {
        self.orders_in_doubt()
    }
    fn accepted_orders(&self) -> &[Intent] {
        self.accepted_orders()
    }
    fn pending_challenge(&self) -> Option<AnyChallenge> {
        self.pending_challenge()
    }
    fn damaged_challenge(&self) -> Option<&DamagedChallenge> {
        self.damaged_challenge()
    }
    fn unsaved(&self) -> Option<&store::Error> {
        self.unsaved()
    }
    fn set_cancel_token(&mut self, token: CancelToken) {
        self.set_cancel_token(token)
    }
    fn save(&mut self) -> Result<(), Error> {
        self.save()
    }
    fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
        self.resolve(id)
    }
    fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
        self.acknowledge(id)
    }
    fn discard_challenge(&mut self) -> Result<bool, Error> {
        self.discard_challenge()
    }
    fn fetch_bank_parameters(&mut self) -> Result<Reply<()>, Error> {
        self.fetch_bank_parameters()
    }
    fn synchronize(&mut self, credentials: &Credentials) -> Stepped<Reply<SyncSummary>, Synchronize> {
        self.synchronize(credentials)
    }
    fn list_tan_media(&mut self, credentials: &Credentials) -> Stepped<Reply<Vec<TanMedium>>, TanMedia> {
        self.list_tan_media(credentials)
    }
    fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        self.manage(credentials, op)
    }
    fn open(&mut self, credentials: &Credentials) -> Stepped<Reply<()>, Login> {
        self.open(credentials)
    }
    fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        self.execute(credentials, op)
    }
    fn resume<O: Operation>(&mut self, credentials: &Credentials, resume: Resume<O>) -> Stepped<Reply<O::Output>, O> {
        self.resume(credentials, resume)
    }
    fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        self.end(credentials)
    }
    fn pages<'a, O: Paged>(&'a mut self, credentials: &'a Credentials, op: O) -> Self::Pages<'a, O> {
        self.pages(credentials, op)
    }
    fn next_page<O: Paged>(pages: &mut Self::Pages<'_, O>) -> Option<Stepped<Reply<O::Output>, O>> {
        pages.next()
    }
    fn resume_page<O: Paged>(pages: &mut Self::Pages<'_, O>, resume: Resume<O>) -> Stepped<Reply<O::Output>, O> {
        pages.resume(resume)
    }
}

impl<T: client::Transport, S: client::Store> Driver for client::Access<T, S> {
    type Pages<'a, O: Paged>
        = client::Pages<'a, T, O, S>
    where
        Self: 'a;

    fn state(&self) -> &AccessState {
        self.state()
    }
    fn dialog_state(&self) -> DialogState {
        self.dialog_state()
    }
    fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), SetupError> {
        self.select_tan_method(id)
    }
    fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), SetupError> {
        self.select_tan_medium(name)
    }
    fn refresh_parameters(&mut self) {
        self.refresh_parameters()
    }
    fn orders_in_doubt(&self) -> &[Intent] {
        self.orders_in_doubt()
    }
    fn accepted_orders(&self) -> &[Intent] {
        self.accepted_orders()
    }
    fn pending_challenge(&self) -> Option<AnyChallenge> {
        self.pending_challenge()
    }
    fn damaged_challenge(&self) -> Option<&DamagedChallenge> {
        self.damaged_challenge()
    }
    fn unsaved(&self) -> Option<&store::Error> {
        self.unsaved()
    }
    fn set_cancel_token(&mut self, token: CancelToken) {
        self.set_cancel_token(token)
    }
    fn save(&mut self) -> Result<(), Error> {
        block_on(self.save())
    }
    fn resolve(&mut self, id: IntentId) -> Result<bool, Error> {
        block_on(self.resolve(id))
    }
    fn acknowledge(&mut self, id: IntentId) -> Result<bool, Error> {
        block_on(self.acknowledge(id))
    }
    fn discard_challenge(&mut self) -> Result<bool, Error> {
        block_on(self.discard_challenge())
    }
    fn fetch_bank_parameters(&mut self) -> Result<Reply<()>, Error> {
        block_on(self.fetch_bank_parameters())
    }
    fn synchronize(&mut self, credentials: &Credentials) -> Stepped<Reply<SyncSummary>, Synchronize> {
        block_on(self.synchronize(credentials))
    }
    fn list_tan_media(&mut self, credentials: &Credentials) -> Stepped<Reply<Vec<TanMedium>>, TanMedia> {
        block_on(self.list_tan_media(credentials))
    }
    fn manage<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        block_on(self.manage(credentials, op))
    }
    fn open(&mut self, credentials: &Credentials) -> Stepped<Reply<()>, Login> {
        block_on(self.open(credentials))
    }
    fn execute<O: Operation>(&mut self, credentials: &Credentials, op: O) -> Stepped<Reply<O::Output>, O> {
        block_on(self.execute(credentials, op))
    }
    fn resume<O: Operation>(&mut self, credentials: &Credentials, resume: Resume<O>) -> Stepped<Reply<O::Output>, O> {
        block_on(self.resume(credentials, resume))
    }
    fn end(&mut self, credentials: &Credentials) -> Result<Reply<()>, Error> {
        block_on(self.end(credentials))
    }
    fn pages<'a, O: Paged>(&'a mut self, credentials: &'a Credentials, op: O) -> Self::Pages<'a, O> {
        self.pages(credentials, op)
    }
    fn next_page<O: Paged>(pages: &mut Self::Pages<'_, O>) -> Option<Stepped<Reply<O::Output>, O>> {
        block_on(pages.next())
    }
    fn resume_page<O: Paged>(pages: &mut Self::Pages<'_, O>, resume: Resume<O>) -> Stepped<Reply<O::Output>, O> {
        block_on(pages.resume(resume))
    }
}
