//! The signature counter of the medium (HBCI B.4 "Doppeleinreichungskontrolle";
//! Formals C.8), with the reserve that a copy written to disk keeps above it.

use super::{Inner, MediumError, SecurityMedium};
use crate::rah::keys::SignatureId;

/// How many signature ids the medium reserves above its counter for the
/// copy it is written to ([`SecurityMedium::signature_id_to_store`]): the
/// ids a crashed process may have signed since its last write. It
/// reserves anew when fewer than half of them are left, so that every
/// write of the medium between the calls of an access covers the next
/// call's 500 messages and more.
const SIGNATURE_ID_RESERVE: u64 = 1000;

impl Inner {
    /// Sets the counter to `next`, the reservation at least to it.
    fn count_from(&mut self, next: SignatureId) {
        self.next_signature_id = next;
        self.reserved_signature_id = self.reserved_signature_id.max(next);
    }

    /// Keeps the reservation at least half a reserve above the counter.
    fn reserve(&mut self) {
        let next = self.next_signature_id.get();
        if self.reserved_signature_id.get().saturating_sub(next) < SIGNATURE_ID_RESERVE / 2 {
            let reserved = next.saturating_add(SIGNATURE_ID_RESERVE).min(SignatureId::LAST.get());
            self.reserved_signature_id = SignatureId::new(reserved).unwrap_or(SignatureId::LAST);
        }
    }
}

impl SecurityMedium {
    /// The next signature id to write with the medium, and to restore it
    /// with ([`SecurityMedium::with_next_signature_id`]): the counter plus a
    /// reserve of up to 1000 ids once the medium has signed.
    ///
    /// The bank refuses an id it has seen as a double submission, but needs
    /// the ids neither in order nor without gaps (HBCI B.4: they "beim
    /// Kreditinstitut nicht in derselben Reihenfolge eintreffen müssen";
    /// Formals C.8: the bank reports "immer die höchste eingereichte
    /// Signatur-ID"). So a medium restored from its last copy skips the ids
    /// that a process signed after writing it and before it crashed, rather
    /// than reusing them and having its next message refused. The reserve
    /// covers what the calls between two writes sign (a write between every
    /// two calls, as the revision asks for, leaves at least 500); a copy
    /// older than that is repaired by a signature-id synchronisation.
    pub fn signature_id_to_store(&self) -> SignatureId {
        let inner = self.lock();
        inner.reserved_signature_id.max(inner.next_signature_id)
    }

    /// Takes the signature id of the next signed message and counts on. The
    /// counter never reaches the reserved value of a synchronisation, so the
    /// last id before it is never taken: then the ids are used up.
    pub(crate) fn take_signature_id(&self) -> Result<SignatureId, MediumError> {
        let mut inner = self.lock();
        let taken = inner.next_signature_id;
        let next = SignatureId::new(taken.get().saturating_add(1)).map_err(|_| MediumError::SignatureIdsExhausted)?;
        inner.count_from(next);
        inner.reserve();
        inner.changed();
        Ok(taken)
    }

    /// Raises the counter above `highest`, the highest signature id the
    /// bank reports (Formals C.8: "der höchste aller zurückgemeldeten Werte
    /// inkrementiert um 1"). Never lowers it: ids between the bank's highest
    /// and the counter may be signed already (HBCI B.4, signatures made
    /// offline).
    pub(crate) fn advance_signature_id(&self, highest: SignatureId) -> Result<(), MediumError> {
        let next = SignatureId::new(highest.get().saturating_add(1)).map_err(|_| MediumError::SignatureIdsExhausted)?;
        let mut inner = self.lock();
        if next > inner.next_signature_id {
            inner.count_from(next);
            inner.changed();
        }
        Ok(())
    }
}
