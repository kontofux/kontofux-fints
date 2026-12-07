//! The dialog of a PIN/TAN management transaction that must be possible
//! without strong customer authentication [PINTAN B.4.3.1]: "Daher wird in
//! einem solchen Fall das Element Segmentkennung in HKTAN ab #6 mit der
//! Segmentkennung des jeweiligen Geschäftsvorfalls belegt, der dann
//! isoliert in diesem Dialog eingereicht wird."

use super::build::{self, Opening};
use super::entry::{check_access, check_synchronised};
use super::plan::{Plan, PlanCx};
use super::procedure;
use super::transmit::Origin;
use super::{Authenticated, Dialog, Open, Operation, Transmit};
use crate::env::Env;
use crate::error::Error;
use crate::security::Credentials;
use crate::setup::Setup;
use crate::state::AccessState;

impl Dialog<Authenticated> {
    /// Builds the initialisation of a dialog in which only `op` is to be
    /// executed: its `HKTAN` process 4 names the segment of `op` instead of
    /// `HKIDN` [PINTAN B.4.3.1], so that the bank can admit the
    /// transaction without strong customer authentication where it must:
    /// the first PIN change and the forced one (`HKPAE`, B.4.3.1.1 and
    /// B.4.3.1.2), the synchronisation of a TAN generator (`HKTSY`,
    /// B.4.3.1.4), locking the access (`HKPSP`, listed in B.4.3.1) and
    /// lifting a PIN lock (`HKPSA`, C.2.3).
    ///
    /// Execute `op` in the opened dialog as its only request, then end the
    /// dialog ("Unmittelbar nach Bestätigung ... muss der Dialog ...
    /// geschlossen werden"). The bank may still demand a TAN for the
    /// initialisation or the transaction; that is a challenge as usual.
    ///
    /// Needs a synchronised access with a TAN method, but no TAN medium: a
    /// method that needs one sends the filler the bank ignores here, as in
    /// [`Dialog::list_tan_media`]. Refused before anything is built when the
    /// bank does not offer `op` ([`Error::NotOffered`]) or the setup is
    /// missing ([`Error::Setup`]).
    pub fn open_for<O: Operation>(
        op: &O,
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<Open<Authenticated>>, Error> {
        check_access(setup, state)?;
        procedure::check_operation(O::KIND, credentials)?;
        let method = check_synchronised(state)?;
        let mut opening = Opening::new(setup, state, method, state.system_id().cloned());
        // [PINTAN B.4.3.1.3] the medium of the method may not be known yet:
        // the filler the bank ignores, as in the dialog of the TAN media.
        opening.medium_filler = true;
        // The operation's own plan refuses what cannot be sent (not
        // offered, outside the bank's limits) before the dialog is opened;
        // the initialisation carries only the segment it names.
        let profile = &opening.context.profile;
        let authorised = super::plan::plan_of(op, &PlanCx { state, profile, answered: None })?.authorised;
        let built = build::signed_init(&opening, &Plan::new(authorised), state, credentials, env)?;
        Ok(Transmit::new(built.request, built.sent, Origin::Fresh, None))
    }
}
