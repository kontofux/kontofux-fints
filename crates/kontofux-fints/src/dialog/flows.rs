//! The operations of the dialog itself: the login, the synchronisation and
//! the list of TAN media, which run in a dialog of their own.

use super::plan::{AnswerCx, Plan, PlanCx};
use super::segments::{HKIDN, hksyn};
use super::{Operation, OperationKind};
use crate::error::Error;
use crate::sealed;
use crate::types::TanMediumName;
use crate::v3::segment::Family;
use crate::v3::segment::pintan::{
    HitabV4, HitabV5, Hktab, HktabV4, HktabV5, TanMediumClass, TanMediumKind, TanMediumStatus,
};

/// Opening an authenticated dialog, as an operation: under PSD2 a bank may
/// demand strong customer authentication for the login itself (PINTAN
/// B.4.3).
///
/// A marker without values: a login is started with `Dialog::open`, it
/// cannot be executed inside an open dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {}

impl sealed::Sealed for Login {}

impl Operation for Login {
    type Output = ();
    const KIND: OperationKind = OperationKind::Login;

    /// The initialisation itself is what is authenticated: `HKTAN` names
    /// `HKIDN` (PINTAN B.4.3.3 Schritt 1a).
    fn plan(&self, _cx: &PlanCx<'_>) -> Result<Plan, Error> {
        Ok(Plan::new(HKIDN))
    }

    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}

/// Synchronisation (Formals C.8): obtains the system id and, with it, the
/// current bank and user parameter data and the TAN methods allowed for the
/// user.
///
/// A marker without values: a synchronisation is started with
/// `Dialog::synchronize`, it cannot be executed inside an open dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Synchronize {}

impl sealed::Sealed for Synchronize {}

impl Operation for Synchronize {
    type Output = SyncSummary;
    const KIND: OperationKind = OperationKind::Synchronize;

    /// `HKSYN` for a new system id in the initialisation (Formals C.8.1).
    fn plan(&self, _cx: &PlanCx<'_>) -> Result<Plan, Error> {
        Ok(Plan::new(HKIDN).segment(hksyn()))
    }

    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<SyncSummary, Error> {
        Ok(SyncSummary { new_system_id: answer.changes().system_id, tan_method_selected: answer.method_selected() })
    }
}

/// What a synchronisation changed. The data itself is in the [`AccessState`](crate::state::AccessState).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSummary {
    new_system_id: bool,
    tan_method_selected: bool,
}

impl SyncSummary {
    /// Whether the bank assigned a new system id.
    pub fn new_system_id(&self) -> bool {
        self.new_system_id
    }

    /// Whether the synchronisation selected a TAN method because exactly one
    /// two-step method is allowed for the user.
    pub fn tan_method_selected(&self) -> bool {
        self.tan_method_selected
    }
}

/// Lists the user's TAN media (`HKTAB`): the devices and lists a TAN can
/// come from. Needed when the chosen TAN method requires a medium name.
///
/// Before a medium is chosen no ordinary dialog can be opened, so the
/// standard defines a dialog of its own for this request (PINTAN
/// B.4.3.1.3): `Dialog::list_tan_media`. Later, with a medium chosen, the
/// operation can also be executed in an open dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TanMedia(());

impl TanMedia {
    /// All TAN media of the user.
    pub fn all() -> Self {
        Self(())
    }
}

impl sealed::Sealed for TanMedia {}

impl Operation for TanMedia {
    type Output = Vec<TanMedium>;
    const KIND: OperationKind = OperationKind::TanMedia;

    /// `HKTAB` for all media of all classes, in version 5 or 4, the highest
    /// both sides support (PINTAN C.3.1.1 a, E.2.1.4 a); a strong
    /// authentication refers to `HKTAB` itself (PINTAN B.4.3.1).
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        let (kind, class) = (TanMediumKind::All, TanMediumClass::All);
        let plan = Plan::new(Hktab::ID);
        Ok(match cx.version::<Hktab>()? {
            4 => plan.segment(HktabV4 { kind, class }),
            _ => plan.segment(HktabV5 { kind, class }),
        })
    }

    /// The named media of `HITAB`; a medium in use or ready for use counts
    /// as active (PINTAN C.3.1.1 b, E.2.1.4 b, "Status").
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<TanMedium>, Error> {
        let mut media: Vec<_> = answer
            .responses::<HitabV5>()?
            .into_iter()
            .flat_map(|hitab| hitab.media)
            .map(|medium| (medium.name, medium.status))
            .collect();
        let older = answer.responses::<HitabV4>()?.into_iter().flat_map(|hitab| hitab.media);
        media.extend(older.map(|medium| (medium.name, medium.status)));
        let active = |status| matches!(status, TanMediumStatus::Active | TanMediumStatus::ActiveFollowUp);
        Ok(media
            .into_iter()
            .filter_map(|(name, status)| Some(TanMedium { name: name?, active: active(status) }))
            .collect())
    }
}

/// One TAN medium of the user (`HITAB`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TanMedium {
    name: TanMediumName,
    active: bool,
}

impl TanMedium {
    /// The name to choose the medium by.
    pub fn name(&self) -> &TanMediumName {
        &self.name
    }

    /// Whether the medium is active and can be used now.
    pub fn is_active(&self) -> bool {
        self.active
    }
}
