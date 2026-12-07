//! Opening a bank message of RAH-10 (HBCI B.5, C.1.3.2.6 steps A5 to M9):
//! decrypt the session key with the user's encryption key that `HNVSK`
//! names, decrypt the data, verify the bank's signature with its trusted
//! signing key. A message without envelope is judged by its signature
//! alone (Formals C.1.3).

use zeroize::Zeroizing;

use super::exchange::SignedAnswer;
use super::keys::{KeyId, SessionKey};
use super::medium::SecurityMedium;
use crate::compat::{Conformance, Deviations};
use crate::limits::Limits;
use crate::security::{ClearText, Opened, SecurityError};
use crate::v3::message::Frame;
use crate::v3::segment::security::{HnshaV2, HnshkV4, HnvsdV1, HnvskV3, KeyKind, SecurityFunction, SecurityMethodCode};
use crate::v3::segment::{DecodeCx, Segment};
use crate::v3::wire::{self, RawSegment, RawValue};

/// The content of the envelope of `message`, decrypted and verified.
pub(super) fn open<'m>(
    medium: &SecurityMedium,
    limits: &Limits,
    message: &Frame<'m>,
) -> Result<Opened<'m>, SecurityError> {
    let outer = message.outer();
    let head = outer.segment(1).filter(|segment| segment.head().id == HnvskV3::ID);
    let data = outer.segment(2).filter(|segment| segment.head().id == HnvsdV1::ID);
    let (Some(head), Some(data)) = (head, data) else { return Err(SecurityError::InvalidEnvelope) };
    let head = decode::<HnvskV3>(&head).ok_or(SecurityError::InvalidEnvelope)?;
    if head.profile.method != SecurityMethodCode::Rah || head.function != SecurityFunction::Encryption {
        return Err(SecurityError::InvalidEnvelope);
    }
    let name = &head.key;
    let id = KeyId::named(name).ok_or(SecurityError::UnknownKey)?;
    let named_user = name.kind == KeyKind::Encryption && name.user == *medium.owner().user();
    let key = medium.decryption_key(id).filter(|_| named_user).ok_or(SecurityError::UnknownKey)?;
    let Some(RawValue::Binary(ciphertext)) = data.de(2) else { return Err(SecurityError::InvalidEnvelope) };
    // A session key that fails its padding check does not end the work at
    // once: the data are decrypted and read with a stand-in key all the
    // same, and the failure is reported at the end. The error is the same
    // either way; so is, as far as it can be, the time, which the sender of
    // a forged message would otherwise measure (raw
    // zero-padded RSA is the standard's choice, HBCI B.5.1).
    let session = key.private().decrypt_session_key(head.encryption.key.as_bytes());
    let key_valid = session.is_ok();
    let session = session.unwrap_or_else(|_| SessionKey::from_bytes([0; SessionKey::LEN]));
    let content = medium.cryptography().decrypt(&session, ciphertext).map_err(|_| SecurityError::Undecryptable);
    let verified = content.and_then(|content| verify_content(medium, limits, &content).map(|()| content));
    if !key_valid {
        return Err(SecurityError::Undecryptable);
    }
    let content = verified?;
    medium.note_answer_for(id);
    Ok(Opened::owned(content))
}

/// Checks the signature inside decrypted content: required while the
/// medium trusts a bank signing key (HBCI B.4, B.6.2.2).
fn verify_content(medium: &SecurityMedium, limits: &Limits, content: &Zeroizing<Vec<u8>>) -> Result<(), SecurityError> {
    let mut deviations = Deviations::within(limits);
    // Content that does not parse did not decrypt to a message.
    let parsed = wire::parse(content, limits, &mut deviations).map_err(|_| SecurityError::Undecryptable)?;
    let segments: Vec<_> = parsed.segments().collect();
    match (signed_part(&segments)?, trusted(medium)) {
        (Some(signed), Some(key)) => signed.verify(medium, &key),
        (None, Some(_)) => Err(SecurityError::Unsigned),
        // A bank without signing key: nothing to check against (HBCI B.4).
        (_, None) => Ok(()),
    }
}

/// Judges a message without envelope by its signature: the segments
/// between message head and tail.
pub(super) fn clear(medium: &SecurityMedium, message: &Frame<'_>) -> Result<ClearText, SecurityError> {
    let outer = message.outer();
    let segments: Vec<_> = outer.segments().skip(1).take(outer.len().saturating_sub(2)).collect();
    match (signed_part(&segments)?, trusted(medium)) {
        (Some(signed), Some(key)) => signed.verify(medium, &key).map(|()| ClearText::Authentic),
        (None, Some(_)) => Ok(ClearText::Unauthenticated),
        (_, None) => Ok(ClearText::BankDoesNotSign),
    }
}

/// The bank's signing key the medium trusts.
fn trusted(medium: &SecurityMedium) -> Option<super::keys::PublicKey> {
    medium.bank_keys().and_then(|keys| keys.signing().map(|key| key.key().clone()))
}

/// A signature over segments: head, tail and the bytes it covers.
struct Signed {
    /// The key the signature head names; `None` for a name no real key has.
    signer: Option<KeyId>,
    tail: HnshaV2,
    covered: Vec<u8>,
}

impl Signed {
    /// Checks the signature with the bank's trusted signing key.
    fn verify(&self, medium: &SecurityMedium, key: &super::keys::PublicKey) -> Result<(), SecurityError> {
        let signature = self.tail.validation.as_ref().ok_or(SecurityError::BadSignature)?;
        medium.cryptography().verify(key, &self.covered, signature.as_bytes()).map_err(|_| SecurityError::BadSignature)
    }
}

/// The signature over `segments` if they start with a signature head:
/// head and tail must belong together (HBCI D "Sicherheitskontrollreferenz"),
/// the tail must be the last segment, and the signature covers everything
/// from the head up to the tail (HBCI B.5, area 1). `None` for unsigned
/// segments.
fn signed_part(segments: &[RawSegment<'_, '_>]) -> Result<Option<Signed>, SecurityError> {
    let Some(first) = segments.first().filter(|segment| segment.head().id == HnshkV4::ID) else { return Ok(None) };
    let (last, covered) = match segments.split_last() {
        Some((last, covered)) if last.head().id == HnshaV2::ID => (last, covered),
        _ => return Err(SecurityError::BadSignature),
    };
    let head = decode::<HnshkV4>(first).ok_or(SecurityError::BadSignature)?;
    let tail = decode::<HnshaV2>(last).ok_or(SecurityError::BadSignature)?;
    if head.profile.method != SecurityMethodCode::Rah || head.control_reference != tail.control_reference {
        return Err(SecurityError::BadSignature);
    }
    // The covered segments in one buffer, a slice at a time: a statement
    // can be megabytes long.
    let len = covered.iter().map(|segment| segment.as_bytes().len()).fold(0, usize::saturating_add);
    let mut bytes = Vec::with_capacity(len);
    covered.iter().for_each(|segment| bytes.extend_from_slice(segment.as_bytes()));
    let covered = bytes;
    let signer = KeyId::named(&head.key).filter(|_| head.key.kind == KeyKind::Signing);
    Ok(Some(Signed { signer, tail, covered }))
}

/// The bank's signature over an answer in clear text, for keys that are
/// verified later (HBCI B.6.2.2 b)): the signing key the head names, the
/// covered bytes and the signature. `None` for an unsigned answer.
pub(crate) fn answer_signature(segments: &[RawSegment<'_, '_>]) -> Result<Option<SignedAnswer>, SecurityError> {
    let Some(signed) = signed_part(segments)? else { return Ok(None) };
    let signature = signed.tail.validation.as_ref().ok_or(SecurityError::BadSignature)?.as_bytes().to_vec();
    Ok(Some(SignedAnswer { signer: signed.signer, signed: signed.covered, signature }))
}

/// Decodes a segment of the bank's message tolerantly.
fn decode<S: Segment>(raw: &RawSegment<'_, '_>) -> Option<S> {
    let mut deviations = Deviations::new();
    S::decode(raw, &mut DecodeCx::new(Conformance::Tolerant, &mut deviations)).ok()
}
