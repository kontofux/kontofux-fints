//! The mock bank's RAH-10 dialogs (HBCI B.6.2, Formals C.1.3, C.8): the
//! checks every signed customer message passes, the key-management
//! messages, and the seal of every answer.

use kontofux_fints::rah::{KeyId, KeyRole, PublicKey, SignatureId};
use kontofux_fints::types::{DialogId, TanMethodId};
use kontofux_fints::v3::segment::security::{HkisaV3, HksakV3, KeyKind};
use kontofux_fints::v3::segment::{EncodeError, Segment};

use super::envelope::{Seal, key_name};
use super::{RahBank, keys};
use crate::bank::Bank;
use crate::bank::fault::At;
use crate::bank::server::reply::{Code, Frame, RahMode};
use crate::bank::server::request::{Request, decode};
use crate::bank::server::{MockDialog, Refusal, Response, abort, frame};

/// What a RAH-10 dialog at the bank is like after key management.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RahDialog {
    /// The dialog end comes unsigned: after a first submission and after a
    /// lock (HBCI B.6.2.3, B.6.2.4).
    pub(crate) unsigned_end: bool,
    /// The bank answers in clear text: after a lock (HBCI B.6.2.4).
    pub(crate) clear: bool,
}

/// Which key of the user a signature must verify with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signer {
    /// The user's current, active signing key.
    Current,
    /// The signing key the message itself submits (HBCI B.6.2.3: the first
    /// submission is signed with the new key).
    Submitted,
}

/// Answers the first message of a dialog where RAH-10 decides it: the first
/// request of the bank's keys, a first submission, and a signed opening the
/// bank refuses. `None` for an initialisation that goes on as usual.
pub(crate) fn opening(bank: &mut Bank, request: &Request<'_>) -> Result<Option<Response>, EncodeError> {
    if bank.scenario.rah.is_none() {
        return Ok(None);
    }
    if request.rah.is_none() {
        let key_request = request.find(HkisaV3::ID).is_some();
        return if key_request { keys::key_request_answer(bank, request).map(Some) } else { Ok(None) };
    }
    let submission = request.find(HksakV3::ID).is_some();
    let signer = if submission { Signer::Submitted } else { Signer::Current };
    if let Some(refusal) = check(bank, request, signer, false) {
        let dialog = bank.server.dialog_id();
        return Ok(Some(abort(frame(request, &dialog)?, refusal)));
    }
    if submission { keys::first_submission(bank, request).map(Some) } else { Ok(None) }
}

/// Checks the signature of a RAH-10 message (HBCI B.5): verified with the
/// user's key, its signature id not used before since the user's keys last
/// changed (HBCI B.4 "Doppeleinreichungskontrolle"), the reserved id of a
/// signature-id synchronisation exempt (Formals C.8). An unsigned message
/// passes only where `unsigned` allows it. The reason for a refusal.
pub(crate) fn check(bank: &mut Bank, request: &Request<'_>, signer: Signer, unsigned: bool) -> Option<Refusal> {
    let submitted = submitted_keys(request);
    let rah = bank.scenario.rah.as_mut()?;
    let Some(signature) = request.rah.as_ref().and_then(|rah| rah.signature.as_ref()) else {
        return (!unsigned).then(|| refusal(9340, "Signatur fehlt."));
    };
    if rah.locked {
        return Some(refusal(9360, "Schlüssel wurde gesperrt."));
    }
    let key = match signer {
        Signer::Current => rah.user_keys.as_ref().filter(|_| rah.ledger.active).map(|(signing, _)| signing.clone()),
        Signer::Submitted => submitted.into_iter().find(|(role, ..)| *role == KeyRole::Signing).map(|(_, _, key)| key),
    };
    let Some(key) = key else { return Some(refusal(9010, "Schlüssel nicht freigeschaltet.")) };
    if rah.crypto.verify(&key, &signature.covered, &signature.value).is_err() {
        rah.ledger.refused_signatures += 1;
        return Some(refusal(9340, "Signatur fehlerhaft."));
    }
    if signature.id == SignatureId::SYNCHRONISATION.get() {
        return None;
    }
    let id = SignatureId::new(signature.id).ok()?;
    if rah.ledger.signature_ids.get(rah.epoch..).is_some_and(|ids| ids.contains(&id)) {
        let text = format!("Doppeleinreichung Signatur-ID {}.", id.get());
        let code = Code::new(3390, &text).parameters([id.get().to_string()]);
        return Some(Refusal { message: vec![Code::new(9800, "Dialog abgebrochen."), code], segments: Vec::new() });
    }
    rah.ledger.signature_ids.push(id);
    None
}

/// The bank ends the dialog because of `code`.
pub(super) fn refusal(code: u16, text: &str) -> Refusal {
    Refusal { message: vec![Code::new(9800, "Dialog abgebrochen."), Code::new(code, text)], segments: Vec::new() }
}

/// The keys an `HKSAK` of `request` submits: role, name and public key
/// (HBCI B.6.1.1).
pub(super) fn submitted_keys(request: &Request<'_>) -> Vec<(KeyRole, KeyId, PublicKey)> {
    let segments = request.incoming.segments().filter(|segment| segment.head().id == HksakV3::ID);
    segments.filter_map(|segment| decode::<HksakV3>(segment).ok()).filter_map(|hksak| submitted(&hksak)).collect()
}

fn submitted(hksak: &HksakV3) -> Option<(KeyRole, KeyId, PublicKey)> {
    let role = match hksak.key.kind {
        KeyKind::Signing => KeyRole::Signing,
        KeyKind::Encryption => KeyRole::Encryption,
        _ => return None,
    };
    let id = KeyId::new(u16::try_from(hksak.key.number.get()).ok()?, u16::try_from(hksak.key.version.get()).ok()?);
    let key = PublicKey::new(hksak.public_key.modulus.as_bytes(), hksak.public_key.exponent.as_bytes());
    Some((role, id.ok()?, key.ok()?))
}

/// The answer to a message the bank cannot decrypt (HBCI B.3.1.1.3: 9030
/// "Fehler bei Entschlüsselung"), in clear text; its dialog, if any, ends.
pub(crate) fn undecryptable(bank: &mut Bank, dialog: &str, number: u16) -> Result<Response, EncodeError> {
    let dialog = match bank.server.dialogs.remove(dialog) {
        Some(_) => dialog.to_owned(),
        None => bank.server.dialog_id(),
    };
    let invalid = |_| EncodeError::Invalid { field: "dialog_id" };
    let frame = Frame {
        dialog: DialogId::new(&dialog).map_err(invalid)?,
        number,
        encryption: None,
        rah: Some(RahMode::Clear),
        seal: None,
    };
    let refusal = refusal(9030, "Fehler bei Entschlüsselung.");
    Ok(abort(frame, refusal))
}

/// Adds the keys to the seal of a RAH-10 answer that `frame` asks for: the
/// bank's signature if it signs, encryption for the user's current key
/// unless in clear text, and the spoiling the scenario asks for at this
/// message (`attempt`, `request`).
pub(crate) fn seal(bank: &mut Bank, request: Option<&Request<'_>>, frame: &mut Frame) -> Result<(), EncodeError> {
    let Some(mode) = frame.rah else { return Ok(()) };
    let attempt = bank.server.attempts;
    let bank_code = bank.scenario.bank.clone();
    let user = bank.scenario.user.clone();
    let Some(rah) = bank.scenario.rah.as_mut() else { return Ok(()) };
    let tamper = take_tamper(rah, attempt, request);
    let signer = match tamper {
        Some(super::Tamper::StripSignature) => None,
        Some(super::Tamper::ForeignSignature) => Some(&rah.encryption),
        _ => rah.signing.as_ref(),
    };
    let signing_id = rah.signing.as_ref().map_or(KeyId::FIRST, |pair| pair.id);
    let signing = match signer {
        Some(pair) => Some((pair.key.clone(), key_name(&bank_code, &keys::holder(), KeyKind::Signing, signing_id)?)),
        None => None,
    };
    let encryption = match (mode, &rah.user_keys) {
        (RahMode::Encrypted, Some((_, key))) => {
            Some((key.clone(), key_name(&bank_code, &user, KeyKind::Encryption, rah.user_key_ids.1)?))
        }
        _ => None,
    };
    frame.seal = Some(Seal { crypto: rah.crypto.clone(), signing, encryption, system_id: None, tamper });
    Ok(())
}

/// The spoiling of the scenario for this message, once.
fn take_tamper(rah: &mut RahBank, attempt: u32, request: Option<&Request<'_>>) -> Option<super::Tamper> {
    let index = rah
        .tampering
        .iter()
        .enumerate()
        .position(|(index, (at, _))| !rah.tampered.contains(&index) && At::fits(*at, attempt, request))?;
    rah.tampered.push(index);
    rah.tampering.get(index).map(|(_, tamper)| *tamper)
}

impl MockDialog {
    /// An anonymous dialog (Formals C.5).
    pub(crate) fn anonymous() -> Self {
        Self {
            next: 2,
            anonymous: true,
            method: TanMethodId::ONE_STEP,
            pending: None,
            payee: None,
            isolated: None,
            rah: None,
        }
    }

    /// A dialog of RAH-10 as `rah` says.
    pub(crate) fn rah(rah: RahDialog) -> Self {
        Self { anonymous: false, rah: Some(rah), ..Self::anonymous() }
    }
}
