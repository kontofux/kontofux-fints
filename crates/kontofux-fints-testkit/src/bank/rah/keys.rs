//! The mock bank's RAH-10 key management (HBCI B.6.2, B.3.1.1.3; Formals
//! C.8): the first key request, the first submission, key changes, locks,
//! the bank's announcement of a new key, and the answer of a signature-id
//! synchronisation.

use kontofux_fints::rah::{KeyRole, LockReason, PublicKey};
use kontofux_fints::types::{DialogId, UserId};
use kontofux_fints::v3::segment::element::{Bin, Num};
use kontofux_fints::v3::segment::security::{
    HiisaV3, HisspV3, HkisaV3, HksakV3, HksspV3, KeyFunction, KeyKind, KeyMessageRelation, PublicKeyGroup,
    PublicKeyUsage, RevocationReason, SecurityTimestamp, TimestampKind,
};
use kontofux_fints::v3::segment::{EncodeError, HisynV4, HkvvbV3, Segment};

use super::envelope::{code, key_name};
use super::server::{RahDialog, refusal, submitted_keys};
use super::{BANK_KEY_HOLDER, BankKeyPair};
use crate::bank::Bank;
use crate::bank::server::parameters::{self, BPD_VERSION};
use crate::bank::server::reply::{Answer, Frame, RahMode, deferred};
use crate::bank::server::request::{Request, decode};
use crate::bank::server::{MockDialog, Response, abort, frame};
use crate::fixtures;

/// The answer to the first request of the bank's keys (HBCI B.6.2.2 b)):
/// `HIISA` for the encryption key and, if the bank signs, its signing key,
/// else 3300 for that request; the parameter data; in clear text, signed
/// by a bank that signs. The anonymous dialog stays open for its end.
pub(super) fn key_request_answer(bank: &mut Bank, request: &Request<'_>) -> Result<Response, EncodeError> {
    let dialog = bank.server.dialog_id();
    let mut frame = frame(request, &dialog)?;
    frame.rah = Some(RahMode::Clear);
    let mut answer = Answer::default();
    answer.message(20, "Auftrag ausgeführt.");
    if let Some(vvb) = request.find(HkvvbV3::ID) {
        let outdated = decode::<HkvvbV3>(vvb).is_ok_and(|hkvvb| hkvvb.bpd_version.get() < u64::from(BPD_VERSION));
        if outdated {
            answer.extend(parameters::bank_parameters(&bank.scenario, vvb.head().number)?);
        }
    }
    let Some(rah) = bank.scenario.rah.as_ref() else { return Ok(Response { answer, frame }) };
    let at = (request.dialog.as_str(), request.number);
    for hkisa in request.incoming.segments().filter(|segment| segment.head().id == HkisaV3::ID) {
        let number = hkisa.head().number;
        let role = decode::<HkisaV3>(hkisa).ok().map(|hkisa| hkisa.key.kind);
        match (role, &rah.signing) {
            (Some(KeyKind::Signing), Some(pair)) => answer.data(hiisa(bank, at, KeyRole::Signing, pair, number)?),
            (Some(KeyKind::Signing), None) => {
                answer.segment(number, 3300, "Kein Schlüssel verfügbar. Keine Signatur von Kreditinstitutsnachrichten.")
            }
            (Some(KeyKind::Encryption), _) => {
                answer.data(hiisa(bank, at, KeyRole::Encryption, &rah.encryption, number)?)
            }
            _ => answer.segment(number, 9010, "Schlüssel unbekannt."),
        };
    }
    bank.ledger.dialogs_opened += 1;
    bank.ledger.anonymous_dialogs += 1;
    bank.server.dialogs.insert(dialog, MockDialog::anonymous());
    Ok(Response { answer, frame })
}

/// `HIISA` with the bank's key `pair` of `role`, answering the `HKISA`
/// numbered `reference` in message `message` of `dialog` (HBCI B.6.1.3).
fn hiisa(
    bank: &Bank,
    (dialog, message): (&str, u16),
    role: KeyRole,
    pair: &BankKeyPair,
    reference: u16,
) -> Result<crate::bank::server::reply::Deferred, EncodeError> {
    let invalid = |_| EncodeError::Invalid { field: "HIISA" };
    let segment = HiisaV3 {
        relation: KeyMessageRelation::Answer,
        exchange_reference: DialogId::new(dialog).map_err(invalid)?,
        message_reference: Num::new(u64::from(message)).map_err(invalid)?,
        function: KeyFunction::StatusNotice,
        key: key_name(&bank.scenario.bank, &holder(), role.kind(), pair.id)?,
        public_key: public_key_group(role, pair.key.public_key())?,
        certificate: None,
    };
    Ok(deferred(segment, Some(reference)))
}

/// The Benutzerkennung of the bank's key names.
pub(super) fn holder() -> UserId {
    UserId::new(BANK_KEY_HOLDER).unwrap_or_else(|_| fixtures::user())
}

/// "Öffentlicher Schlüssel" of RAH-10 (HBCI D; B.1.5).
fn public_key_group(role: KeyRole, key: &PublicKey) -> Result<PublicKeyGroup, EncodeError> {
    let (usage, mode) = match role {
        KeyRole::Signing => (PublicKeyUsage::Signing, 19),
        KeyRole::Encryption => (PublicKeyUsage::Encryption, 2),
    };
    let bin = |bytes: &[u8]| Bin::new(bytes.to_vec()).map_err(|_| EncodeError::Invalid { field: "public key" });
    Ok(PublicKeyGroup {
        usage,
        mode: code(mode)?,
        algorithm: code(10)?,
        modulus: bin(key.modulus())?,
        modulus_kind: code(12)?,
        exponent: bin(key.exponent())?,
        exponent_kind: code(13)?,
    })
}

/// The first submission of the user's keys (HBCI B.6.2.3): the bank keeps
/// them, active at once or after the INI letter (3310/0010 or 3320/0020),
/// and the dialog ends unsigned.
pub(super) fn first_submission(bank: &mut Bank, request: &Request<'_>) -> Result<Response, EncodeError> {
    let dialog = bank.server.dialog_id();
    let frame = frame(request, &dialog)?;
    let keys = submitted_keys(request);
    let numbers: Vec<u16> = request
        .incoming
        .segments()
        .filter(|segment| segment.head().id == HksakV3::ID)
        .map(|segment| segment.head().number)
        .collect();
    let mut answer = Answer::default();
    let Some(rah) = bank.scenario.rah.as_mut() else { return Ok(Response { answer, frame }) };
    let find = |role: KeyRole| keys.iter().find(|(found, ..)| *found == role).cloned();
    let (Some(signing), Some(encryption)) = (find(KeyRole::Signing), find(KeyRole::Encryption)) else {
        return Ok(abort(frame, refusal(9010, "Signier- und Chiffrierschlüssel erforderlich.")));
    };
    rah.ledger.submitted.extend([signing.2.clone(), encryption.2.clone()]);
    rah.user_keys = Some((signing.2, encryption.2));
    rah.user_key_ids = (signing.1, encryption.1);
    rah.ledger.active = !rah.letter_required;
    rah.locked = false;
    rah.epoch = rah.ledger.signature_ids.len().saturating_sub(1);
    for number in numbers {
        if rah.letter_required {
            answer.segment(number, 3310, "Ini-Brief erforderlich.");
            answer.segment(number, 10, "Öffentlicher Schlüssel wurde entgegengenommen.");
        } else {
            answer.segment(number, 3320, "Ini-Brief nicht erforderlich.");
            answer.segment(number, 20, "Öffentlicher Schlüssel wurde freigeschaltet.");
        }
    }
    let rah_dialog = RahDialog { unsigned_end: true, clear: false };
    bank.ledger.dialogs_opened += 1;
    bank.server.dialogs.insert(dialog, MockDialog::rah(rah_dialog));
    Ok(Response { answer, frame })
}

/// A key-management message in an open dialog: a key change (`HKSAK`,
/// HBCI B.6.2.1) or a lock (`HKSSP`, B.6.2.4). `None` for anything else.
pub(crate) fn key_management(
    bank: &mut Bank,
    request: &Request<'_>,
    frame: Frame,
) -> Result<Option<Response>, EncodeError> {
    if request.find(HksakV3::ID).is_some() {
        return Ok(Some(Response { answer: key_change(bank, request), frame }));
    }
    match request.find(HksspV3::ID) {
        Some(segment) => lock(bank, request, frame, segment.head().number).map(Some),
        None => Ok(None),
    }
}

/// The bank takes the new keys and uses them from its answer on (HBCI
/// B.3.1.1.3); the signature ids of the new key start over.
fn key_change(bank: &mut Bank, request: &Request<'_>) -> Answer {
    let mut answer = Answer::default();
    let keys = submitted_keys(request);
    let Some(rah) = bank.scenario.rah.as_mut() else { return answer };
    let Some((mut signing, mut encryption)) = rah.user_keys.clone() else { return answer };
    for (role, id, key) in keys {
        rah.ledger.submitted.push(key.clone());
        match role {
            KeyRole::Signing => (signing, rah.user_key_ids.0) = (key, id),
            KeyRole::Encryption => (encryption, rah.user_key_ids.1) = (key, id),
        }
    }
    rah.user_keys = Some((signing, encryption));
    rah.ledger.changes += 1;
    rah.epoch = rah.ledger.signature_ids.len();
    let numbers = request.incoming.segments().filter(|segment| segment.head().id == HksakV3::ID);
    for number in numbers.map(|segment| segment.head().number) {
        answer.segment(number, 20, "Öffentlicher Schlüssel wurde geändert.");
    }
    answer
}

/// The bank locks the user's keys and confirms it with `HISSP`, signed in
/// clear text, as it answers the rest of the dialog (HBCI B.6.2.4).
fn lock(bank: &mut Bank, request: &Request<'_>, mut frame: Frame, number: u16) -> Result<Response, EncodeError> {
    let mut answer = Answer::default();
    let Some(segment) = request.find(HksspV3::ID) else { return Ok(Response { answer, frame }) };
    let hkssp = decode::<HksspV3>(segment).map_err(|_| EncodeError::Invalid { field: "HKSSP" })?;
    let reason = match hkssp.reason {
        RevocationReason::Compromised => LockReason::Compromised,
        RevocationReason::SuspectedCompromise => LockReason::SuspectedCompromise,
        RevocationReason::OtherReasons | RevocationReason::Other(_) => LockReason::Other,
    };
    if let Some(rah) = bank.scenario.rah.as_mut() {
        rah.ledger.locks.push(reason);
        rah.locked = true;
    }
    if let Some(dialog) = bank.server.dialogs.get_mut(&request.dialog) {
        dialog.rah = Some(RahDialog { unsigned_end: true, clear: true });
    }
    let now = fixtures::now();
    let invalid = |_| EncodeError::Invalid { field: "HISSP" };
    let confirmation = HisspV3 {
        relation: KeyMessageRelation::Answer,
        exchange_reference: DialogId::new(&request.dialog).map_err(invalid)?,
        message_reference: Num::new(u64::from(request.number)).map_err(invalid)?,
        function: KeyFunction::RevocationConfirmation,
        key: hkssp.key,
        reason: hkssp.reason,
        timestamp: Some(SecurityTimestamp {
            kind: TimestampKind::CertificateRevocation,
            date: Some(now.date()),
            time: Some(now.time()),
        }),
        certificate: None,
    };
    answer.segment(number, 20, "Schlüssel wurde erfolgreich gesperrt.");
    answer.data(deferred(confirmation, Some(number)));
    frame.rah = Some(RahMode::Clear);
    Ok(Response { answer, frame })
}

/// The `HKISA` of an initialisation that name an older encryption key of
/// the bank than its current one: their answer announces the new key (HBCI
/// B.3.1.1.3).
pub(crate) fn outdated(bank: &Bank, request: &Request<'_>) -> Vec<u16> {
    let Some(rah) = bank.scenario.rah.as_ref().filter(|_| request.rah.is_some()) else { return Vec::new() };
    let current = u64::from(rah.encryption.id.version());
    let segments = request.incoming.segments().filter(|segment| segment.head().id == HkisaV3::ID);
    segments
        .filter(|segment| {
            decode::<HkisaV3>(*segment)
                .is_ok_and(|hkisa| hkisa.key.kind == KeyKind::Encryption && hkisa.key.version.get() < current)
        })
        .map(|segment| segment.head().number)
        .collect()
}

/// `HIISA` with the bank's current encryption key for each of the `HKISA`
/// numbered `requests` in the first message of the dialog (HBCI B.3.1.1.3,
/// Formals C.3.2).
pub(crate) fn announce(bank: &Bank, requests: &[u16], answer: &mut Answer) -> Result<(), EncodeError> {
    let Some(rah) = bank.scenario.rah.as_ref() else { return Ok(()) };
    for number in requests {
        answer.data(hiisa(bank, ("0", 1), KeyRole::Encryption, &rah.encryption, *number)?);
    }
    Ok(())
}

/// `HISYN` of a signature-id synchronisation (Formals C.8.2.2): the highest
/// signature id of the user's current keys, `0` if there is none.
pub(crate) fn signature_id_answer(bank: &Bank) -> Result<HisynV4, EncodeError> {
    let rah = bank.scenario.rah.as_ref();
    let ids = rah.and_then(|rah| rah.ledger.signature_ids.get(rah.epoch..)).unwrap_or_default();
    let highest = ids.iter().map(|id| id.get()).max().unwrap_or(0);
    let signature_id = Num::new(highest).map_err(|_| EncodeError::Invalid { field: "signature_id" })?;
    Ok(HisynV4 { system_id: None, message_number: None, signature_id: Some(signature_id), signature_id_ds: None })
}
