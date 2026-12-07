//! Locking the user's keys (HBCI B.3.2, B.6.2.4).

use kontofux_fints::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::rah::LockReason;
use kontofux_fints_keys::KeyFile;

use crate::support::fixtures::{passphrase, ready, synchronised};
use crate::support::{Flavour, KeyDriver};

both_drivers!(a_confirmed_lock_stops_the_medium);

fn a_confirmed_lock_stops_the_medium<F: Flavour>() {
    let (bank, _, file) = ready();
    let mut access = synchronised::<F>(&bank, &file);
    let credentials = file.credentials();

    let locked = access.lock_keys(&credentials, LockReason::Compromised).unwrap().into_value();

    assert_eq!(locked.reason, LockReason::Compromised);
    assert!(file.medium().is_locked());
    assert_eq!(bank.rah().unwrap().locks(), [LockReason::Compromised]);
    // [HBCI B.3.2] "Anschließend muss der Kunde … eine erneute
    // Erstinitialisierung durchführen": nothing is signed any more, before
    // anything is sent.
    let messages = bank.ledger().messages().len();
    let refused = access.open(&credentials).unwrap_err();
    assert!(matches!(refused, Error::Security(SecurityError::Locked)), "{refused:?}");
    assert_eq!(bank.ledger().messages().len(), messages);
    let restored = KeyFile::unlock(&file.to_bytes().unwrap(), &passphrase()).unwrap();
    assert!(restored.medium().is_locked());
}
