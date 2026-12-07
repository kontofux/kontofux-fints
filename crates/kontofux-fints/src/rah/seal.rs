//! Sealing a customer message with RAH-10 (HBCI B.5): sign head and data,
//! then encrypt head, data and tail with a fresh session key.

use zeroize::Zeroizing;

use super::keys::{BankKeys, SignatureId};
use super::medium::SecurityMedium;
use crate::env::Env;
use crate::security::heads::{self, code, invalid, key_name};
use crate::security::{Body, SealMeta, SealedBody, Sealing, SecurityError, control_reference};
use crate::v3::message::{MessageBuilder, MessageHeader};
use crate::v3::segment::codec;
use crate::v3::segment::element::{An, Bin, Num};
use crate::v3::segment::security::{
    Compression, EncryptionAlgorithm, HashAlgorithm, HnshaV2, HnshkV4, HnvskV3, KeyKind, KeyName, Profile,
    SecurityArea, SecurityFunction, SecurityMethodCode, SecurityRole, SignatureAlgorithm,
};

/// The number of the signature head (HBCI B.5, Formals B.8).
const SIGNATURE_HEAD: u16 = 2;

/// Seals `body` as `meta.sealing` says: signed and encrypted, or encrypted
/// only (HBCI B.6.2.3, B.6.2.4).
pub(super) fn seal(
    medium: &SecurityMedium,
    body: &Body<'_>,
    meta: &SealMeta,
    env: &mut Env<'_>,
) -> Result<SealedBody, SecurityError> {
    if meta.sealing.signs() && medium.is_locked() {
        return Err(SecurityError::Locked);
    }
    let bank = medium.bank_keys().ok_or(SecurityError::NoBankKeys)?;
    let (content, count) = match meta.sealing {
        Sealing::Unsigned => (Zeroizing::new(body.as_bytes().to_vec()), body.count()),
        Sealing::Signed | Sealing::ReservedId | Sealing::Probe => {
            (sign(medium, body, meta, env)?, body.count().checked_add(2).ok_or_else(|| invalid("segments"))?)
        }
    };
    encrypt(medium, &bank, &content, count, meta, env)
}

/// Signature head, body and signature tail, signed with the user's signing
/// key (HBCI B.5.1, B.5.2): the signature covers head and body.
fn sign(
    medium: &SecurityMedium,
    body: &Body<'_>,
    meta: &SealMeta,
    env: &mut Env<'_>,
) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
    let key = match meta.sealing {
        Sealing::Probe => medium.staged_signing_key(),
        Sealing::Signed | Sealing::ReservedId | Sealing::Unsigned => medium.signing_key(),
    };
    let key = key.ok_or(SecurityError::Locked)?;
    let reference = control_reference(env)?;
    let id = match meta.sealing {
        Sealing::ReservedId | Sealing::Probe => SignatureId::SYNCHRONISATION,
        Sealing::Signed | Sealing::Unsigned => medium.take_signature_id()?,
    };
    let name = key_name(&meta.bank, meta.user.clone(), KeyKind::Signing, key.id().number(), key.id().version())?;
    let head = signature_head(meta, env, reference.clone(), id, name)?;
    let mut content = Zeroizing::new(codec::to_bytes(&head, SIGNATURE_HEAD, None)?);
    content.extend_from_slice(body.as_bytes());
    let signature = key.private().sign(&content, env.entropy)?;
    let tail_number = SIGNATURE_HEAD.checked_add(body.count()).and_then(|n| n.checked_add(1));
    let tail = HnshaV2 {
        control_reference: reference,
        validation: Some(Bin::new(signature).map_err(|_| invalid("validation"))?),
        user_signature: None,
    };
    content.extend_from_slice(&codec::to_bytes(&tail, tail_number.ok_or_else(|| invalid("segments"))?, None)?);
    Ok(content)
}

/// `HNSHK` of RAH-10 (HBCI B.5.1): function 2, area 1, role 1, the hash
/// `1:6:1` and the signature `6:10:19` of the profile (B.1.5).
fn signature_head(
    meta: &SealMeta,
    env: &Env<'_>,
    control_reference: An<14>,
    id: SignatureId,
    key: KeyName,
) -> Result<HnshkV4, SecurityError> {
    Ok(HnshkV4 {
        profile: profile()?,
        function: SecurityFunction::Authentication,
        control_reference,
        area: SecurityArea::HeadAndData,
        role: SecurityRole::Issuer,
        identification: heads::identification(meta.system_id.as_ref())?,
        reference_number: Num::new(id.get()).map_err(|_| invalid("reference_number"))?,
        timestamp: heads::timestamp(env.now),
        hash: HashAlgorithm { usage: code(1), algorithm: code(6), parameter_kind: code(1), parameter: None },
        signature: SignatureAlgorithm { usage: code(6), algorithm: code(10), mode: code(19) },
        key,
        certificate: None,
    })
}

/// Encrypts `content` (`count` segments) for the bank's encryption key and
/// writes the message (HBCI B.5.3, B.5.4; B.2.2.1 Abbildung 3).
fn encrypt(
    medium: &SecurityMedium,
    bank: &BankKeys,
    content: &[u8],
    count: u16,
    meta: &SealMeta,
    env: &mut Env<'_>,
) -> Result<SealedBody, SecurityError> {
    let crypto = medium.cryptography();
    let session = crypto.new_session_key()?;
    let encrypted_key = crypto.encrypt_session_key(bank.encryption().key(), &session)?;
    let ciphertext = crypto.encrypt(&session, content)?;
    let head = encryption_head(bank, encrypted_key, meta, env)?;
    let header = MessageHeader {
        protocol: meta.protocol,
        dialog_id: meta.dialog.clone(),
        number: meta.message_number,
        reference: None,
    };
    let mut message = MessageBuilder::encrypted(header, head);
    message.push_encrypted(&ciphertext, count)?;
    Ok(SealedBody::new(message.finish()?))
}

/// `HNVSK` of RAH-10 (HBCI B.5.3): function 4, AES-256-CBC (`2:2:14`) with
/// the session key encrypted for the bank's key (`6`, KYP), the zero IV
/// (`1`, IVC), the bank's encryption key by the name its `HIISA` gave.
fn encryption_head(
    bank: &BankKeys,
    encrypted_key: Vec<u8>,
    meta: &SealMeta,
    env: &Env<'_>,
) -> Result<HnvskV3, SecurityError> {
    let encryption = bank.encryption();
    let id = encryption.id();
    Ok(HnvskV3 {
        profile: profile()?,
        function: SecurityFunction::Encryption,
        role: SecurityRole::Issuer,
        identification: heads::identification(meta.system_id.as_ref())?,
        timestamp: heads::timestamp(env.now),
        encryption: EncryptionAlgorithm {
            usage: code(2),
            mode: code(2),
            algorithm: code(14),
            key: Bin::new(encrypted_key).map_err(|_| invalid("session key"))?,
            key_kind: code(6),
            iv_kind: code(1),
            iv: None,
        },
        key: key_name(&meta.bank, encryption.holder().clone(), KeyKind::Encryption, id.number(), id.version())?,
        compression: Compression::None,
        certificate: None,
    })
}

/// `RAH:10` (HBCI B.1.5).
pub(super) fn profile() -> Result<Profile, SecurityError> {
    heads::profile(SecurityMethodCode::Rah, 10)
}
