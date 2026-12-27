//! Sending a transaction once more with `HKTAN` when the bank demands
//! strong authentication for it against its own `HIPINS`.
//!
//! Some banks exempt balance and statement requests from a TAN in `HIPINS`
//! (PINTAN B.8.1), then answer them without `HKTAN` with 9075 "Starke
//! Kundenauthentifizierung notwendig" (Codes B.4) while the dialog stays
//! open (Consorsbank, HypoVereinsbank: docs/GUIDE.md "Bank specifics").
//! The engine records that as a [`Symptom`], so that every later request
//! of the transaction carries `HKTAN`, and keeps the request on the dialog;
//! the driver sends it once more. Never an order: 9075 declined it, the
//! symptom makes the user's next attempt carry `HKTAN`, and an order is
//! never sent twice on its own. Nor a request that must not need the user
//! ([`Plan::unattended`](super::plan::Plan::unattended)): with `HKTAN` the
//! bank could ask for a TAN.

use super::build::Sent;
use super::handle::Again;
use super::transmit::Origin;
use super::{Authenticated, Dialog, Exec, Operation, Refused, Transmit, build, procedure};
use crate::compat::Symptom;
use crate::env::Env;
use crate::error::{DialogFate, Error};
use crate::feedback::ReturnCode;
use crate::security::Credentials;
use crate::state::AccessState;

/// What a request sent without `HKTAN` leaves to be sent once more.
pub(super) struct Untanned {
    again: Again,
    version: u16,
    /// An order, or a request that must not need the user: never sent
    /// again on its own.
    once: bool,
}

impl Untanned {
    /// The transaction of `sent`, if it went out without `HKTAN` in a
    /// two-step dialog.
    pub(super) fn of(sent: &mut Sent) -> Option<Self> {
        let segments = std::mem::take(&mut sent.untanned);
        let version = segments.first()?.head().version;
        Some(Self {
            again: Again { authorised: sent.authorised, segments },
            version,
            once: sent.order || sent.unattended,
        })
    }

    /// Records a 9075 in `error` for the transaction, so that it carries
    /// `HKTAN` from now on, and, for a request that may be sent again
    /// and while the dialog stays open, keeps the request on it to be sent
    /// once more. An order is never sent again on its own: 9075 declined
    /// it.
    pub(super) fn settle(self, error: &Error, dialog: Option<&mut Dialog<Authenticated>>, state: &mut AccessState) {
        if !error.feedback().is_some_and(|feedback| feedback.contains(ReturnCode::SCA_MISSING)) {
            return;
        }
        state.observe(Symptom::new(self.again.authorised, self.version, ReturnCode::SCA_MISSING));
        if let Some(dialog) = dialog.filter(|_| !self.once && error.dialog() == DialogFate::Alive) {
            dialog.again = Some(Box::new(self.again));
        }
    }
}

impl Dialog<Authenticated> {
    /// Whether the last request was a transaction the bank answered with
    /// 9075 for lack of `HKTAN`, which [`Self::execute_again`] sends once
    /// more.
    pub(crate) fn can_execute_again(&self) -> bool {
        self.again.is_some()
    }

    /// Sends the transaction of the last request once more, now with
    /// `HKTAN` process 4 (PINTAN B.4.2.1.1). Refused, with the dialog back,
    /// when there is none or the request cannot be built.
    pub(crate) fn execute_again<O: Operation>(
        mut self,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Exec<O>>, Refused<Self>> {
        let Some(again) = self.again.take() else {
            return Err(Refused::new(self, Error::Cancelled));
        };
        let built = procedure::check_dialog(&self, credentials)
            .and_then(|()| build::again(&self, &again, state, credentials, env));
        match built {
            Ok(built) => Ok(Transmit::new(built.request, built.sent, Origin::Dialog(self), None)),
            Err(error) => Err(Refused::new(self, error)),
        }
    }
}
