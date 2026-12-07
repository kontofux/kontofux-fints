//! The plaintext of a key file: the medium as tagged, length-prefixed
//! sections (crate documentation, "The key file"). All integers big-endian.
//!
//! | Tag | Section | Body |
//! |---|---|---|
//! | 1 | owner | country u16, bank code (u8 length, UTF-8), user id (u8 length, UTF-8) |
//! | 2 | profile | `RAH:10` |
//! | 3 | user key pair | role u8 (`S` or `V`), state u8 (0 current, 1 staged), number u16, version u16, PKCS#8 DER |
//! | 4 | bank key | role u8 (`S` or `V`), number u16, version u16, holder (u8 length, UTF-8), modulus (u16 length), exponent |
//! | 5 | next signature id | u64 |
//! | 6 | lock | u8 (0 or 1) |
//!
//! Reading is strict: an unknown tag, a section twice, a missing section or
//! a value the core refuses make the content corrupt.

mod bytes;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use kontofux_fints::rah::{BankKey, BankKeys, KeyId, KeyOwner, KeyRole, PublicKey, SignatureId};
use kontofux_fints::types::{BankCode, UserId};
use zeroize::Zeroizing;

use self::bytes::{put_id, put_short, section};
use super::params::KeyFileError;
use super::reader::Reader;
use crate::key::SoftwareKey;

const OWNER: u8 = 1;
const PROFILE: u8 = 2;
const USER_KEY: u8 = 3;
const BANK_KEY: u8 = 4;
const SIGNATURE_ID: u8 = 5;
const LOCK: u8 = 6;

/// The one profile of a key file (HBCI B.1.5).
const RAH_10: &[u8] = b"RAH:10";

/// One of the user's key pairs on the medium.
pub(super) struct StoredKey {
    pub(super) role: KeyRole,
    pub(super) staged: bool,
    pub(super) id: KeyId,
    pub(super) key: Arc<SoftwareKey>,
}

/// The medium as the file holds it.
pub(super) struct Content {
    pub(super) owner: KeyOwner,
    pub(super) user_keys: Vec<StoredKey>,
    pub(super) bank: Option<BankKeys>,
    pub(super) next_signature_id: SignatureId,
    pub(super) locked: bool,
}

impl Content {
    /// The plaintext, erased when dropped.
    pub(super) fn encode(&self) -> Result<Zeroizing<Vec<u8>>, KeyFileError> {
        let mut out = Zeroizing::new(Vec::new());
        let mut owner = Vec::new();
        owner.extend_from_slice(&self.owner.bank().country().to_be_bytes());
        put_short(&mut owner, self.owner.bank().code().as_bytes())?;
        put_short(&mut owner, self.owner.user().as_str().as_bytes())?;
        section(&mut out, OWNER, &owner)?;
        section(&mut out, PROFILE, RAH_10)?;
        for stored in &self.user_keys {
            let mut body = Zeroizing::new(vec![role_code(stored.role), u8::from(stored.staged)]);
            put_id(&mut body, stored.id);
            body.extend_from_slice(&stored.key.to_pkcs8_der()?);
            section(&mut out, USER_KEY, &body)?;
        }
        if let Some(bank) = &self.bank {
            let keys = [(KeyRole::Encryption, Some(bank.encryption())), (KeyRole::Signing, bank.signing())];
            for (role, key) in keys.into_iter().filter_map(|(role, key)| Some((role, key?))) {
                section(&mut out, BANK_KEY, &bank_key(role, key)?)?;
            }
        }
        section(&mut out, SIGNATURE_ID, &self.next_signature_id.get().to_be_bytes())?;
        section(&mut out, LOCK, &[u8::from(self.locked)])?;
        Ok(out)
    }

    /// Reads a plaintext. Untrusted only in the sense that a bug or a
    /// foreign writer could have made it: it was authenticated.
    pub(super) fn decode(plaintext: &[u8]) -> Result<Self, KeyFileError> {
        let mut parts = Parts::default();
        let mut reader = Reader::new(plaintext, KeyFileError::Corrupt);
        while !reader.is_empty() {
            let tag = reader.byte()?;
            let length = usize::try_from(reader.u32()?).map_err(|_| KeyFileError::Corrupt)?;
            parts.add(tag, reader.sub(length)?)?;
        }
        parts.finish()
    }
}

/// The sections read so far.
#[derive(Default)]
struct Parts {
    owner: Option<KeyOwner>,
    profile: bool,
    user_keys: Vec<StoredKey>,
    bank_encryption: Option<BankKey>,
    bank_signing: Option<BankKey>,
    next_signature_id: Option<SignatureId>,
    locked: Option<bool>,
}

impl Parts {
    fn add(&mut self, tag: u8, mut body: Reader<'_>) -> Result<(), KeyFileError> {
        match tag {
            OWNER => set_once(&mut self.owner, read_owner(&mut body)?)?,
            PROFILE if !self.profile && body.rest() == RAH_10 => {
                self.profile = true;
                body.take_rest();
            }
            USER_KEY => self.user_keys.push(read_user_key(&mut body)?),
            BANK_KEY => {
                let (role, key) = read_bank_key(&mut body)?;
                match role {
                    KeyRole::Encryption => set_once(&mut self.bank_encryption, key)?,
                    KeyRole::Signing => set_once(&mut self.bank_signing, key)?,
                }
            }
            SIGNATURE_ID => {
                let id = SignatureId::new(body.u64()?).map_err(|_| KeyFileError::Corrupt)?;
                set_once(&mut self.next_signature_id, id)?;
            }
            LOCK => {
                let locked = match body.byte()? {
                    0 => false,
                    1 => true,
                    _ => return Err(KeyFileError::Corrupt),
                };
                set_once(&mut self.locked, locked)?;
            }
            _ => return Err(KeyFileError::Corrupt),
        }
        if body.is_empty() { Ok(()) } else { Err(KeyFileError::Corrupt) }
    }

    fn finish(self) -> Result<Content, KeyFileError> {
        let owner = self.owner.ok_or(KeyFileError::Corrupt)?;
        let next_signature_id = self.next_signature_id.ok_or(KeyFileError::Corrupt)?;
        let locked = self.locked.ok_or(KeyFileError::Corrupt)?;
        if !self.profile {
            return Err(KeyFileError::Corrupt);
        }
        for role in KeyRole::ALL {
            for staged in [false, true] {
                let count = self.user_keys.iter().filter(|key| key.role == role && key.staged == staged).count();
                if count > 1 || (!staged && count == 0) {
                    return Err(KeyFileError::Corrupt);
                }
            }
        }
        let bank = match (self.bank_encryption, self.bank_signing) {
            (Some(encryption), signing) => Some(BankKeys::new(encryption, signing)),
            (None, None) => None,
            (None, Some(_)) => return Err(KeyFileError::Corrupt),
        };
        Ok(Content { owner, user_keys: self.user_keys, bank, next_signature_id, locked })
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T) -> Result<(), KeyFileError> {
    if slot.replace(value).is_some() { Err(KeyFileError::Corrupt) } else { Ok(()) }
}

fn read_owner(body: &mut Reader<'_>) -> Result<KeyOwner, KeyFileError> {
    let country = body.u16()?;
    let code = body.short_text()?;
    let user = body.short_text()?;
    let bank = BankCode::new(country, code).map_err(|_| KeyFileError::Corrupt)?;
    Ok(KeyOwner::new(bank, UserId::new(user).map_err(|_| KeyFileError::Corrupt)?))
}

fn read_user_key(body: &mut Reader<'_>) -> Result<StoredKey, KeyFileError> {
    let role = read_role(body)?;
    let staged = match body.byte()? {
        0 => false,
        1 => true,
        _ => return Err(KeyFileError::Corrupt),
    };
    let id = read_id(body)?;
    let key = SoftwareKey::from_pkcs8_der(body.take_rest()).map_err(|_| KeyFileError::Corrupt)?;
    Ok(StoredKey { role, staged, id, key: Arc::new(key) })
}

fn read_bank_key(body: &mut Reader<'_>) -> Result<(KeyRole, BankKey), KeyFileError> {
    let role = read_role(body)?;
    let id = read_id(body)?;
    let holder = UserId::new(body.short_text()?).map_err(|_| KeyFileError::Corrupt)?;
    let modulus_len = usize::from(body.u16()?);
    let modulus = body.take(modulus_len)?;
    let exponent = body.take_rest();
    let key = PublicKey::new(modulus, exponent).map_err(|_| KeyFileError::Corrupt)?;
    Ok((role, BankKey::new(id, holder, key)))
}

fn read_role(body: &mut Reader<'_>) -> Result<KeyRole, KeyFileError> {
    match body.byte()? {
        b'S' => Ok(KeyRole::Signing),
        b'V' => Ok(KeyRole::Encryption),
        _ => Err(KeyFileError::Corrupt),
    }
}

fn read_id(body: &mut Reader<'_>) -> Result<KeyId, KeyFileError> {
    KeyId::new(body.u16()?, body.u16()?).map_err(|_| KeyFileError::Corrupt)
}

/// The role as the file writes it: the Schlüsselart of HBCI D, `S` or `V`.
fn role_code(role: KeyRole) -> u8 {
    match role {
        KeyRole::Signing => b'S',
        KeyRole::Encryption => b'V',
    }
}

fn bank_key(role: KeyRole, key: &BankKey) -> Result<Vec<u8>, KeyFileError> {
    let mut body = vec![role_code(role)];
    put_id(&mut body, key.id());
    put_short(&mut body, key.holder().as_str().as_bytes())?;
    let modulus = key.key().modulus();
    body.extend_from_slice(&u16::try_from(modulus.len()).map_err(|_| KeyFileError::Corrupt)?.to_be_bytes());
    body.extend_from_slice(modulus);
    body.extend_from_slice(key.key().exponent());
    Ok(body)
}
