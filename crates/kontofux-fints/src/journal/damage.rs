//! A pending challenge that the record holds but that cannot be read: the
//! check (the value is [`crate::outcome::DamagedChallenge`]).

use super::StoredChallenge;
use crate::sca::AnyChallenge;
use crate::state::StateError;

/// Reads a stored challenge's bytes completely and checks that they suspend
/// the kind of operation the record names.
pub(super) fn check(stored: &StoredChallenge) -> Result<(), StateError> {
    let challenge = AnyChallenge::from_bytes(&stored.bytes)?;
    if challenge.kind() != stored.kind {
        return Err(StateError::WrongKind);
    }
    Ok(())
}
