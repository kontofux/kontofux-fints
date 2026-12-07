//! Which credentials fit a call: the transactions of the PIN/TAN procedure
//! need PIN credentials [PINTAN C.1–C.3], and a dialog keeps the security
//! procedure of its initialisation to its end [PINTAN B.1; HBCI B.1.1].
//! Checked before anything is built, so that a PIN never travels in a key
//! dialog and a key dialog is never sealed with a PIN.

use super::{Authenticated, Dialog, OperationKind};
use crate::error::{Error, NotOffered};
use crate::security::{Credentials, SecurityMethod};

/// Refuses `credentials` of another procedure than `dialog`'s.
pub(crate) fn check_dialog(dialog: &Dialog<Authenticated>, credentials: &Credentials) -> Result<(), Error> {
    check(dialog.mechanism, credentials)
}

/// Refuses key credentials for a transaction of the PIN/TAN procedure.
pub(crate) fn check_operation(kind: OperationKind, credentials: &Credentials) -> Result<(), Error> {
    match pin_tan_only(kind) {
        true => check(SecurityMethod::Pin, credentials),
        false => Ok(()),
    }
}

fn check(required: SecurityMethod, credentials: &Credentials) -> Result<(), Error> {
    let given = credentials.method();
    match given == required {
        true => Ok(()),
        false => Err(Error::NotOffered(NotOffered::WrongCredentials { required, given })),
    }
}

/// The transactions of the PIN/TAN procedure: managing the PIN [PINTAN
/// C.1, C.2] and the TAN media [PINTAN C.3].
fn pin_tan_only(kind: OperationKind) -> bool {
    matches!(
        kind,
        OperationKind::ChangePin
            | OperationKind::LockPin
            | OperationKind::UnlockPin
            | OperationKind::TanMedia
            | OperationKind::RegisterMobile
            | OperationKind::ActivateMobile
            | OperationKind::ChangeMobile
            | OperationKind::RemoveTanMedium
            | OperationKind::ActivateTanGenerator
            | OperationKind::SynchronizeTanGenerator
    )
}

/// Refuses a security medium of another user or bank than the dialog's
/// access ([`Error::WrongAccess`]), before a signature id is taken or
/// anything is sent: signed with the wrong key, the message would count as a
/// false signature, and after a few of those the bank locks the keys (HBCI
/// B.3.2).
pub(crate) fn check_owner(owner: &crate::setup::AccessId, credentials: &Credentials) -> Result<(), Error> {
    match credentials.rah_medium() {
        Some(medium) if *medium.owner() != crate::rah::KeyOwner::of(owner) => Err(Error::WrongAccess),
        _ => Ok(()),
    }
}
