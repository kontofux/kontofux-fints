//! The decisions of the key-management calls (HBCI B.6.2) that need no
//! I/O.

use crate::error::{Error, ProtocolError};
use crate::feedback::Reply;
use crate::rah::{KeyRole, KeysChanged, MediumError};
use crate::security::{Credentials, SecurityError};

/// Refuses a key change before any I/O when the medium has nothing staged.
pub(crate) fn check_staged(credentials: &Credentials) -> Result<(), Error> {
    match credentials.rah_medium() {
        Some(medium) if KeyRole::ALL.iter().all(|role| medium.staged_key(*role).is_none()) => {
            Err(Error::Security(SecurityError::Medium(MediumError::NothingStaged)))
        }
        _ => Ok(()),
    }
}

/// Whether a key change should be probed with the staged keys after the
/// bank refused a dialog with the current ones (HBCI B.6.2.1 Hinweis): the
/// bank's refusal, not a failure on the way, and a signing key staged.
pub(crate) fn may_probe(error: &Error, credentials: &Credentials) -> bool {
    let refused = matches!(
        error,
        Error::Protocol(ProtocolError::Aborted(_)) | Error::Rejected(_) | Error::WrongPin(_) | Error::AccessLocked(_)
    );
    let staged = matches!(credentials.rah_medium(), Some(medium) if medium.staged_key(KeyRole::Signing).is_some());
    refused && staged
}

/// Makes the staged keys current when the bank answered the dialog just
/// opened for the staged encryption key: it took the change already (HBCI
/// B.3.1.1.3, B.6.2.1 Hinweis). `None` if it did not.
pub(crate) fn adopt_if_in_use(credentials: &Credentials) -> Result<Option<Reply<KeysChanged>>, Error> {
    let Some(medium) = credentials.rah_medium() else { return Ok(None) };
    if !medium.staged_in_use() {
        return Ok(None);
    }
    let roles = medium.adopt_staged().map_err(SecurityError::Medium)?;
    Ok(Some(Reply::new(KeysChanged { roles, already_in_effect: true })))
}
