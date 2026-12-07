//! The async twin of [`crate::blocking`]'s state: the same calls with `async`.

use kontofux_fints::cancel::CancelToken;
use kontofux_fints::client::DialogState;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::{Account, Capabilities, TanMethod};
use kontofux_fints::types::{TanMediumName, TanMethodId};
use kontofux_fints_formats::Limits;

use super::Bank;
use crate::error::Error;

impl<T, S> Bank<T, S> {
    /// The async twin of [`blocking::Bank::setup`](crate::blocking::Bank::setup).
    pub fn setup(&self) -> &Setup {
        self.access.setup()
    }

    /// The async twin of [`blocking::Bank::document_limits`](crate::blocking::Bank::document_limits).
    pub fn document_limits(&self) -> &Limits {
        &self.facade.limits
    }

    /// The async twin of [`blocking::Bank::cancel_token`](crate::blocking::Bank::cancel_token).
    pub fn cancel_token(&self) -> &CancelToken {
        self.access.cancel_token()
    }

    /// The async twin of [`blocking::Bank::set_cancel_token`](crate::blocking::Bank::set_cancel_token).
    pub fn set_cancel_token(&mut self, token: CancelToken) {
        self.access.set_cancel_token(token);
    }

    /// The async twin of [`blocking::Bank::is_logged_in`](crate::blocking::Bank::is_logged_in).
    pub fn is_logged_in(&self) -> bool {
        self.access.dialog_state() == DialogState::Open
    }

    /// The async twin of [`blocking::Bank::dialog_state`](crate::blocking::Bank::dialog_state).
    pub fn dialog_state(&self) -> DialogState {
        self.access.dialog_state()
    }

    /// The async twin of [`blocking::Bank::state_bytes`](crate::blocking::Bank::state_bytes).
    pub fn state_bytes(&mut self) -> Vec<u8> {
        self.facade.saved(self.access.state());
        self.access.state().to_bytes()
    }

    /// The async twin of [`blocking::Bank::state_changed`](crate::blocking::Bank::state_changed).
    pub fn state_changed(&self) -> bool {
        self.facade.changed(self.access.state())
    }

    /// The async twin of [`blocking::Bank::tan_methods`](crate::blocking::Bank::tan_methods).
    pub fn tan_methods(&self) -> &[TanMethod] {
        self.access.state().tan_methods()
    }

    /// The async twin of [`blocking::Bank::selected_tan_method`](crate::blocking::Bank::selected_tan_method).
    pub fn selected_tan_method(&self) -> Option<&TanMethod> {
        self.access.state().selected_tan_method()
    }

    /// The async twin of [`blocking::Bank::tan_method_required`](crate::blocking::Bank::tan_method_required).
    pub fn tan_method_required(&self) -> bool {
        let state = self.access.state();
        !state.uses_one_step() && state.selected_tan_method().is_none()
    }

    /// The async twin of [`blocking::Bank::select_tan_method`](crate::blocking::Bank::select_tan_method).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), Error> {
        self.access.select_tan_method(id).map_err(Error::Choice)
    }

    /// The async twin of [`blocking::Bank::tan_medium_required`](crate::blocking::Bank::tan_medium_required).
    pub fn tan_medium_required(&self) -> bool {
        self.access.state().tan_medium_required()
    }

    /// The async twin of [`blocking::Bank::select_tan_medium`](crate::blocking::Bank::select_tan_medium).
    ///
    /// # Errors
    ///
    /// As there.
    pub fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), Error> {
        self.access.select_tan_medium(name).map_err(Error::Choice)
    }

    /// The async twin of [`blocking::Bank::known_accounts`](crate::blocking::Bank::known_accounts).
    pub fn known_accounts(&self) -> &[Account] {
        self.access.state().user().map(|user| user.accounts()).unwrap_or_default()
    }

    /// The async twin of [`blocking::Bank::depots`](crate::blocking::Bank::depots).
    pub fn depots(&self) -> Vec<Account> {
        crate::depot::depots(self.access.state())
    }

    /// The async twin of [`blocking::Bank::capabilities`](crate::blocking::Bank::capabilities).
    pub fn capabilities(&self) -> Capabilities<'_> {
        self.access.state().capabilities()
    }

    /// The async twin of [`blocking::Bank::refresh_parameters`](crate::blocking::Bank::refresh_parameters).
    pub fn refresh_parameters(&mut self) {
        self.access.refresh_parameters();
    }
}
