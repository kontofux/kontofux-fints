//! Checking an operation before it is sent: the refusals that need no
//! answer of the bank, made at the time an application prepares an order
//! instead of when it submits it.

use crate::dialog::DialogContext;
use crate::dialog::plan::{PlanCx, plan_of};
use crate::error::Error;
use crate::setup::Setup;
use crate::state::AccessState;

use super::Operation;

/// Plans `op` against the parameter data `state` holds for `setup`, exactly
/// as sending it would, and refuses it as sending would: a transaction the
/// bank does not offer or the user parameter data rule out
/// ([`Error::NotOffered`]), what the bank's parameters forbid (a rhythm or
/// day of a standing order, a dated change or deletion, a schema), a value
/// that cannot be encoded ([`Error::Invalid`]). Nothing is sent and no
/// dialog is needed; the bank's own checks still decide on submission.
///
/// # Errors
///
/// The error sending `op` under `state` would give before anything is sent.
///
/// # Examples
///
/// ```
/// use kontofux_fints::op::{CreateStandingOrder, StandingOrderSchedule, preflight};
/// use kontofux_fints::state::AccessState;
/// # use kontofux_fints_testkit::fixtures;
///
/// let setup = fixtures::setup();
/// let schedule = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1)?;
/// let order = CreateStandingOrder::new(fixtures::account(), fixtures::transfer_document(100, "E2E"), schedule);
/// // Without parameter data the bank offers nothing yet.
/// assert!(preflight(&order, &setup, &AccessState::new()).is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn preflight<O: Operation>(op: &O, setup: &Setup, state: &AccessState) -> Result<(), Error> {
    let context = DialogContext::new(setup, state, None);
    plan_of(op, &PlanCx { state, profile: &context.profile, answered: None }).map(drop)
}
