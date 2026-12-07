//! The one dialog of an access (docs/API.md §7): the access owns it,
//! and every call finds it there.

use std::sync::Arc;

use super::Machine;
use crate::dialog::{Authenticated, Dialog, Operation, Refused};
use crate::error::Error;
use crate::outcome::Unsettled;
use crate::sca::{Challenge, Resume};
use crate::security::Credentials;
use crate::types::DialogId;

/// Where the dialog of the access is.
#[derive(Debug, Default)]
pub(super) enum Slot {
    /// There is none.
    #[default]
    Idle,
    /// It is open and takes requests.
    Open(Box<Dialog<Authenticated>>),
    /// It is inside a challenge the application holds.
    Suspended(Suspension),
    /// A request is on its way with it. A call that finds the slot so was
    /// interrupted (a dropped future, a panicking transport): the dialog
    /// went with it.
    InFlight,
}

/// A call suspended by a challenge.
#[derive(Debug)]
pub(super) struct Suspension {
    dialog: DialogId,
    /// The credentials a management transaction leaves the user with
    /// (`Operation::credentials_after`, a PIN change): its dialog is ended
    /// with them. Only in memory, never stored.
    after: Option<Credentials>,
}

/// The state of the dialog of an access, as the application sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogState {
    /// No dialog is open: `open` starts one; calls with a dialog of their
    /// own (`synchronize`, `list_tan_media`, `manage`) can run.
    Closed,
    /// A dialog is open: `execute`, `pages` and `end` work in it.
    Open,
    /// A challenge the application holds suspends a call: only `resume`
    /// with its answer goes on. Dropping the challenge closes the dialog.
    Suspended,
}

/// How a call with an operation leaves the dialog once the operation is
/// done.
#[derive(Debug)]
pub(super) enum Ending {
    /// The dialog stays open for the next call.
    Keep,
    /// The dialog is one of its own call: it is ended (`HKEND`), with the
    /// credentials the operation leaves the user with, if it changes them.
    Alone { after: Option<Credentials>, changes_credentials: bool },
}

impl Ending {
    /// How a resumed call ends: as the challenge says, with the credentials
    /// the suspended call kept in memory.
    pub(super) fn of<O: Operation>(resume: &Resume<O>, after: Option<Credentials>) -> Self {
        match resume.alone() {
            true => {
                Self::Alone { after, changes_credentials: resume.kind() == crate::dialog::OperationKind::ChangePin }
            }
            false => Self::Keep,
        }
    }

    pub(super) fn alone(&self) -> bool {
        matches!(self, Self::Alone { .. })
    }

    /// The credentials to keep while the call is suspended.
    pub(super) fn into_after(self) -> Option<Credentials> {
        match self {
            Self::Keep => None,
            Self::Alone { after, .. } => after,
        }
    }
}

impl Machine {
    /// The state of the dialog of the access.
    pub(crate) fn dialog_state(&self) -> DialogState {
        match &self.slot {
            Slot::Open(_) => DialogState::Open,
            Slot::Suspended(_) if Arc::strong_count(&self.seat) > 1 => DialogState::Suspended,
            Slot::Suspended(_) | Slot::Idle | Slot::InFlight => DialogState::Closed,
        }
    }

    /// Forgets a dialog that went away without the access: the challenge
    /// holding it was dropped, or the call that had it was interrupted.
    fn tidy(&mut self) {
        if self.dialog_state() == DialogState::Closed {
            self.slot = Slot::Idle;
        }
    }

    /// Admits a call that opens a dialog of its own: the access has no
    /// other one.
    pub(super) fn vacant(&mut self) -> Result<(), Error> {
        self.ready()?;
        self.tidy();
        match self.slot {
            Slot::Idle => Ok(()),
            _ => Err(Error::Busy),
        }
    }

    /// Admits a new order of kind `O`: the record has room for it
    /// ([`Limits::max_order_records`](crate::limits::Limits::max_order_records);
    /// docs/API.md §3.5).
    pub(super) fn admit<O: Operation>(&self) -> Result<(), Error> {
        self.ready()?;
        let (accepted, in_doubt) = (self.journal.accepted().len(), self.journal.intents().len());
        let limit = self.setup.limits().max_order_records;
        match O::KIND.is_order() && accepted.saturating_add(in_doubt) >= limit {
            true => Err(Error::OrdersUnsettled(Unsettled::new(accepted, in_doubt, limit))),
            false => Ok(()),
        }
    }

    /// Takes the open dialog out for a request; the slot says a request is
    /// in flight until the call puts the dialog back.
    pub(super) fn take_open(&mut self) -> Result<Dialog<Authenticated>, Error> {
        self.ready()?;
        self.tidy();
        match std::mem::replace(&mut self.slot, Slot::InFlight) {
            Slot::Open(dialog) => Ok(*dialog),
            other => {
                self.slot = other;
                Err(Error::Busy)
            }
        }
    }

    /// Puts the dialog of a request that was refused before sending back.
    pub(super) fn put_back(&mut self, refused: Refused<Dialog<Authenticated>>) -> Error {
        let (dialog, error) = refused.into_parts();
        self.slot = Slot::Open(Box::new(dialog));
        error
    }

    /// Marks that a request opening a new dialog is on its way.
    pub(super) fn opening(&mut self) {
        self.slot = Slot::InFlight;
    }

    /// The dialog is open after a call.
    pub(super) fn keep_open(&mut self, dialog: Dialog<Authenticated>) {
        self.slot = Slot::Open(Box::new(dialog));
    }

    /// The dialog is gone after a call, or was one of its own.
    pub(super) fn close(&mut self) {
        self.slot = Slot::Idle;
    }

    /// The call is suspended by `challenge`, which the application gets.
    pub(super) fn suspend<O: Operation>(&mut self, challenge: &mut Challenge<O>, after: Option<Credentials>) {
        challenge.dialog_mut().occupy(&self.seat);
        self.slot = Slot::Suspended(Suspension { dialog: challenge.dialog().clone(), after });
    }

    /// Admits the answer `resume`: to the challenge that suspends the
    /// access's call, or, while the access has no dialog, to one loaded from
    /// its bytes (after a restart). Returns how the call ends.
    pub(super) fn claim<O: Operation>(&mut self, resume: &Resume<O>) -> Result<Ending, Error> {
        self.ready()?;
        self.tidy();
        let held = resume.holds(&self.seat);
        match std::mem::replace(&mut self.slot, Slot::InFlight) {
            Slot::Suspended(suspension) if held && suspension.dialog == *resume.dialog() => {
                Ok(Ending::of(resume, suspension.after))
            }
            Slot::Idle if !held => Ok(Ending::of(resume, None)),
            other => {
                self.slot = other;
                Err(Error::Busy)
            }
        }
    }

    /// Gives up a claim whose answer was refused before anything was sent
    /// because it belongs to another access: the slot is as before.
    pub(super) fn unclaim(&mut self) {
        self.slot = Slot::Idle;
    }
}
