//! What the bank's answers to key management mean (HBCI B.6.1, B.6.2;
//! Formals C.8.2), and the bank keys an initialisation answer announces
//! (HBCI B.3.1.1.3).

use crate::dialog::answer::Answer;
use crate::dialog::build::Sent;
use crate::dialog::{Authenticated, Dialog};
use crate::error::{Error, ProtocolError};
use crate::feedback::{Class, Rejection, ReturnCode};
use crate::rah::{
    BankKey, BankKeys, FetchedBankKeys, KeyId, KeyRole, KeysChanged, KeysLocked, KeysSubmitted, LockReason, PublicKey,
    SecurityMedium, SignatureId, answer_signature,
};
use crate::security::{Credentials, Sealing, SecurityError};
use crate::types::Timestamp;
use crate::v3::segment::security::{HiisaV3, HisspV3, KeyKind, RevocationReason};
use crate::v3::segment::{DecodeCx, HisynV4, Segment};
use crate::v3::wire::RawSegment;

/// 3310 "Ini-Brief erforderlich" and 3320 "Ini-Brief nicht erforderlich"
/// [Codes B.3].
const LETTER_REQUIRED: u16 = ReturnCode::LETTER_REQUIRED.get();
const LETTER_NOT_REQUIRED: u16 = ReturnCode::LETTER_NOT_REQUIRED.get();

/// What reading the result of a key-management message needs: the answer,
/// the request, the medium, and the dialog, whose end the result may change.
///
/// Public only nominally: it lives in a private module, so the hidden
/// method of [`super::KeyManagement`] that takes it is callable in this
/// crate only.
pub struct KeyCx<'a, 'm> {
    answer: &'a Answer<'m>,
    sent: &'a Sent,
    medium: &'a SecurityMedium,
    dialog: &'a mut Dialog<Authenticated>,
}

impl<'a, 'm> KeyCx<'a, 'm> {
    pub(super) fn new(
        answer: &'a Answer<'m>,
        sent: &'a Sent,
        medium: &'a SecurityMedium,
        dialog: &'a mut Dialog<Authenticated>,
    ) -> Self {
        Self { answer, sent, medium, dialog }
    }

    fn has(&self, code: u16) -> bool {
        self.answer.feedback.iter().any(|item| item.code().get() == code)
    }

    /// The answer to the first submission (HBCI B.6.2.3 b); B.3.1.1.2 step
    /// 3). Its dialog ends unsigned: the keys are not active yet (Formals
    /// I.2.7).
    pub(super) fn submitted(&mut self) -> KeysSubmitted {
        self.dialog.end_sealing = Sealing::Unsigned;
        let letter_required = match (self.has(LETTER_REQUIRED), self.has(LETTER_NOT_REQUIRED)) {
            (true, _) => Some(true),
            (false, true) => Some(false),
            (false, false) => None,
        };
        let feedback = &self.answer.feedback;
        let activated = self
            .sent
            .parts
            .iter()
            .any(|number| feedback.for_segment(*number).any(|item| item.code() == ReturnCode::EXECUTED));
        KeysSubmitted { letter_required, activated }
    }

    /// The bank's highest signature id of a signature-id synchronisation
    /// (Formals C.8.2.2, `HISYN` element 4), which raises the medium's
    /// counter above it; `None` for 0, a bank that has seen no signature of
    /// the key yet, whose next id is the first. The end of this dialog
    /// carries the reserved id too, so the counter stays where the bank's
    /// answer put it.
    pub(super) fn highest_signature_id(&mut self) -> Result<Option<SignatureId>, Error> {
        self.dialog.end_sealing = Sealing::ReservedId;
        let missing = || Error::Protocol(ProtocolError::MissingSegment(HisynV4::ID));
        let hisyn = self.decoded::<HisynV4>().into_iter().next().ok_or_else(missing)?;
        let value = hisyn.signature_id.map(|id| id.get()).ok_or_else(missing)?;
        if value == 0 {
            return Ok(None);
        }
        let highest = SignatureId::new(value).map_err(|_| missing())?;
        self.medium.advance_signature_id(highest).map_err(SecurityError::Medium)?;
        Ok(Some(highest))
    }

    /// The bank's confirmation of a key change (HBCI B.6.2.1 b)): the staged
    /// keys become current (B.3.1.1.3).
    ///
    /// Only on the bank's success code for an `HKSAK` (an error for one is
    /// a refusal already, [`check_accepted`]): a wrong commit locks the user
    /// out (the medium would sign with keys the bank does not have). An
    /// answer with warnings only, or with codes for other segments only,
    /// leaves the keys staged and is [`ProtocolError::Undecided`];
    /// `probe_key_change` finds out what the bank holds.
    pub(super) fn changed(&mut self) -> Result<KeysChanged, Error> {
        let feedback = &self.answer.feedback;
        let confirmed = self
            .sent
            .parts
            .iter()
            .any(|number| feedback.for_segment(*number).any(|item| item.code().class() == Class::Success));
        if !confirmed {
            return Err(Error::Protocol(ProtocolError::Undecided(feedback.clone())));
        }
        let roles = self.medium.commit_staged().map_err(SecurityError::Medium)?;
        Ok(KeysChanged { roles, already_in_effect: false })
    }

    /// The bank's acceptance of a dialog signed with the staged signing key
    /// (HBCI B.6.2.1 Hinweis): it took the key change already. The staged
    /// keys become current, the counter rises above the bank's highest id
    /// for the new key, and the dialog ends with the reserved id like every
    /// signature-id synchronisation.
    pub(super) fn adopted(&mut self) -> Result<KeysChanged, Error> {
        self.highest_signature_id()?;
        let roles = self.medium.adopt_staged().map_err(SecurityError::Medium)?;
        Ok(KeysChanged { roles, already_in_effect: true })
    }

    /// The bank's confirmation of a lock (HBCI B.6.1.5, B.6.2.4 b)): the
    /// medium signs no more, the dialog end is encrypted but not signed, and
    /// the bank answers it in clear text.
    pub(super) fn locked(&mut self) -> Result<KeysLocked, Error> {
        let missing = || Error::Protocol(ProtocolError::MissingSegment(HisspV3::ID));
        let hissp = self.decoded::<HisspV3>().into_iter().next().ok_or_else(missing)?;
        self.medium.mark_locked();
        self.dialog.end_sealing = Sealing::Unsigned;
        self.dialog.clear_answers = true;
        let reason = match hissp.reason {
            RevocationReason::Compromised => LockReason::Compromised,
            RevocationReason::SuspectedCompromise => LockReason::SuspectedCompromise,
            RevocationReason::OtherReasons | RevocationReason::Other(_) => LockReason::Other,
        };
        let effective = hissp.timestamp.and_then(|stamp| Some(Timestamp::new(stamp.date?, stamp.time?)));
        Ok(KeysLocked { reason, effective })
    }

    /// The segments `S` of the answer, read as the dialog reads answers;
    /// segments that do not decode are left out.
    fn decoded<S: Segment>(&self) -> Vec<S> {
        decoded(self.answer, self.sent)
    }
}

/// The segments `S` of `answer`; those that do not decode are left out.
fn decoded<S: Segment>(answer: &Answer<'_>, sent: &Sent) -> Vec<S> {
    let conformance = sent.context.profile.conformance();
    let mut deviations = crate::compat::Deviations::within(&sent.context.limits);
    let mut cx = DecodeCx::new(conformance, &mut deviations);
    answer
        .incoming
        .segments()
        .filter(|segment| segment.head().id == S::ID && segment.head().version == S::VERSION)
        .filter_map(|segment| S::decode(&segment, &mut cx).ok())
        .collect()
}

/// Refuses an answer that refuses one of the key-management segments: the
/// bank declined it, and nothing of it took effect (HBCI B.6.2).
pub(super) fn check_accepted(answer: &Answer<'_>, sent: &Sent) -> Result<(), Error> {
    let declined = sent
        .parts
        .iter()
        .any(|number| answer.feedback.for_segment(*number).any(|item| item.code().class() == Class::Error));
    match declined {
        true => Err(Error::Rejected(Rejection::new(answer.feedback.clone(), answer.deviations.as_slice().to_vec()))),
        false => Ok(()),
    }
}

/// The bank's keys in the answer to the first key request (HBCI B.6.2.2
/// b), B.6.1.3), with the bank's signature over the answer if it signed.
pub(super) fn fetched(answer: &Answer<'_>, sent: &Sent) -> Result<FetchedBankKeys, Error> {
    let mut encryption = None;
    let mut signing = None;
    for hiisa in decoded::<HiisaV3>(answer, sent) {
        let (role, key) = bank_key(&hiisa)?;
        match role {
            KeyRole::Encryption => encryption = Some(key),
            KeyRole::Signing => signing = Some(key),
        }
    }
    let encryption = encryption.ok_or(Error::Protocol(ProtocolError::MissingSegment(HiisaV3::ID)))?;
    let segments: Vec<RawSegment<'_, '_>> = answer.incoming.segments().collect();
    let signature = answer_signature(&segments)?;
    Ok(FetchedBankKeys::new(BankKeys::new(encryption, signing), signature))
}

/// A key of the bank as `HIISA` delivers it: its role, name and public key,
/// refused unless RAH-10 allows it ([`SecurityError::InvalidBankKey`]).
fn bank_key(hiisa: &HiisaV3) -> Result<(KeyRole, BankKey), Error> {
    let invalid = || Error::Security(SecurityError::InvalidBankKey);
    let role = match hiisa.key.kind {
        KeyKind::Signing => KeyRole::Signing,
        KeyKind::Encryption => KeyRole::Encryption,
        _ => return Err(invalid()),
    };
    let id = KeyId::named(&hiisa.key).ok_or_else(invalid)?;
    let public = &hiisa.public_key;
    let key = PublicKey::new(public.modulus.as_bytes(), public.exponent.as_bytes()).map_err(|_| invalid())?;
    Ok((role, BankKey::new(id, hiisa.key.user.clone(), key)))
}

/// Adopts newer bank keys that the answer to an initialisation announces
/// (`HIISA`, HBCI B.3.1.1.3), if the answer was opened from its envelope
/// and verified with the bank's trusted signing key: only that signature
/// vouches for them. Anything else is left alone; the user then fetches the
/// keys and verifies them with the bank's letter.
pub(crate) fn adopt_announced(answer: &Answer<'_>, sent: &Sent, credentials: &Credentials) {
    let Some(medium) = credentials.rah_medium() else { return };
    let Some(current) = medium.bank_keys() else { return };
    if !answer.enveloped || current.signing().is_none() {
        return;
    }
    for hiisa in decoded::<HiisaV3>(answer, sent) {
        let Ok((role, key)) = bank_key(&hiisa) else { continue };
        let known = match role {
            KeyRole::Signing => current.signing(),
            KeyRole::Encryption => Some(current.encryption()),
        };
        if known.is_some_and(|known| key.id().version() > known.id().version()) {
            medium.adopt_bank_key(role, key);
        }
    }
}
