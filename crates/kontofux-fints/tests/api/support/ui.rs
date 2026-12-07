//! A stand-in for the application's user interface, as `docs/GUIDE.md`
//! uses one: it answers at once with the test user's values and keeps
//! everything it was asked to show, so that a test can check that the
//! bank's texts reached the user unaltered.

use std::cell::RefCell;
use std::time::Duration;

use kontofux_fints::op::TanMedium;
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{DecoupledPrompt, PayeeCheck, TanPrompt};
use kontofux_fints::state::TanMethod;
use kontofux_fints::types::{Tan, TanMediumName, TanMethodId};
use kontofux_fints_testkit::fixtures;

/// The user: knows the PIN and the TAN, confirms payee checks if told to.
pub struct Ui {
    shown: RefCell<Vec<String>>,
    waited: RefCell<Vec<Duration>>,
    confirms_payee: bool,
}

impl Ui {
    /// A user who confirms payee checks.
    pub fn new() -> Self {
        Self { shown: RefCell::default(), waited: RefCell::default(), confirms_payee: true }
    }

    /// A user who declines payee checks.
    pub fn declining_payees() -> Self {
        Self { confirms_payee: false, ..Self::new() }
    }

    pub fn credentials(&self) -> Credentials {
        fixtures::credentials()
    }

    pub fn show(&self, text: &str) {
        self.shown.borrow_mut().push(text.to_owned());
    }

    /// Whether `text` was shown exactly as given.
    pub fn has_shown(&self, text: &str) -> bool {
        self.shown.borrow().iter().any(|shown| shown == text)
    }

    pub fn choose_tan_method(&self, methods: &[TanMethod]) -> Option<TanMethodId> {
        methods.first().map(TanMethod::id)
    }

    pub fn choose_tan_medium(&self, media: &[TanMedium]) -> Option<TanMediumName> {
        media.iter().find(|medium| medium.is_active()).map(|medium| medium.name().clone())
    }

    pub fn ask_tan(&self, prompt: &TanPrompt) -> Tan {
        self.show(prompt.text());
        fixtures::tan()
    }

    pub fn show_approval_request(&self, prompt: &DecoupledPrompt) {
        self.show(prompt.text());
    }

    pub fn confirm_payee(&self, check: &PayeeCheck) -> bool {
        if let Some(notice) = check.notice() {
            self.show(notice);
        }
        self.confirms_payee
    }

    /// The application's timer: noted, not slept.
    pub fn wait(&self, duration: Duration) {
        self.waited.borrow_mut().push(duration);
    }

    /// The waits the application was asked for.
    pub fn waited(&self) -> Vec<Duration> {
        self.waited.borrow().clone()
    }
}
