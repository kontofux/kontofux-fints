//! The bank's side of the RAH-10 envelope (HBCI B.5): opening a customer
//! message with the bank's encryption key, and sealing an answer, signed
//! with the bank's signing key and encrypted for the user's encryption key,
//! or signed in clear text. The protocol is written from the specification
//! with the library's segment types; the cryptography comes from the test
//! through the core's traits.

use std::fmt;
use std::sync::Arc;

use kontofux_fints::env::Entropy;
use kontofux_fints::rah::{Cryptography, KeyId, PrivateKey, PublicKey, SessionKey};
use kontofux_fints::types::{BankCode, SystemId, UserId};
use kontofux_fints::v3::message::{MessageBuilder, MessageHeader};
use kontofux_fints::v3::segment::element::{An, Bin, Num};
use kontofux_fints::v3::segment::security::{
    AlgorithmCode, Compression, EncryptionAlgorithm, HashAlgorithm, HnshaV2, HnshkV4, HnvskV3, KeyKind, KeyName,
    Profile, SecurityArea, SecurityFunction, SecurityIdentification, SecurityMethodCode, SecurityParty, SecurityRole,
    SecurityTimestamp, SignatureAlgorithm, TimestampKind,
};
use kontofux_fints::v3::segment::{EncodeError, codec};

use super::{RahBank, Tamper};
use crate::env::InsecureCountingEntropy;
use crate::fixtures;

/// `RAH:10` (HBCI B.1.5).
pub(crate) fn profile() -> Result<Profile, EncodeError> {
    Ok(Profile { method: SecurityMethodCode::Rah, version: num(10, "profile")? })
}

/// Decrypts the content of a customer message encrypted for the bank's key
/// that `head` names: the current one, or the previous one while the bank
/// still accepts it (HBCI B.3.1.1.3). `None` if the bank cannot decrypt it.
/// (A test bank's copy of synthetic data: not erased.)
pub(crate) fn open(rah: &RahBank, head: &HnvskV3, ciphertext: &[u8]) -> Option<Vec<u8>> {
    let named = KeyId::new(u16::try_from(head.key.number.get()).ok()?, u16::try_from(head.key.version.get()).ok()?);
    let named = named.ok()?;
    let previous = rah.previous.as_ref().filter(|_| !rah.retired);
    let pair = [Some(&rah.encryption), previous].into_iter().flatten().find(|pair| pair.id == named)?;
    let session = pair.key.decrypt_session_key(head.encryption.key.as_bytes()).ok()?;
    rah.crypto.decrypt(&session, ciphertext).ok().map(|content| content.to_vec())
}

/// How the bank seals one answer.
#[derive(Clone)]
pub(crate) struct Seal {
    pub(crate) crypto: Arc<dyn Cryptography>,
    /// The key the answer is signed with and the name the signature head
    /// gives it; `None` for an unsigned answer.
    pub(crate) signing: Option<(Arc<dyn PrivateKey>, KeyName)>,
    /// The user's encryption key the answer is encrypted for, with its
    /// name; `None` for an answer in clear text.
    pub(crate) encryption: Option<(PublicKey, KeyName)>,
    /// The customer's system id, named as the receiving party.
    pub(crate) system_id: Option<SystemId>,
    pub(crate) tamper: Option<Tamper>,
}

impl fmt::Debug for Seal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Seal")
            .field("signed", &self.signing.is_some())
            .field("encrypted", &self.encryption.is_some())
            .field("tamper", &self.tamper)
            .finish_non_exhaustive()
    }
}

impl Seal {
    /// Whether the answer carries a signature head (segment 2), so that its
    /// data start at segment 3.
    pub(crate) fn signs(&self) -> bool {
        self.signing.is_some()
    }

    /// The message of `count` data segments `body`, numbered from 3 if
    /// signed, from 2 otherwise.
    pub(crate) fn message(&self, header: MessageHeader, body: &[u8], count: u16) -> Result<Vec<u8>, EncodeError> {
        let mut entropy = InsecureCountingEntropy::default();
        let (content, count) = match &self.signing {
            Some((key, name)) => (self.sign(key.as_ref(), name, body, count, &mut entropy)?, count.saturating_add(2)),
            None => (body.to_vec(), count),
        };
        match &self.encryption {
            Some((key, name)) => self.encrypt(header, key, name, &content, count, &mut entropy),
            None => {
                let mut message = MessageBuilder::new(header);
                message.push_encoded(&content, count)?;
                message.finish()
            }
        }
    }

    /// Signature head, data and tail (HBCI B.5.1, B.5.2).
    fn sign(
        &self,
        key: &dyn PrivateKey,
        name: &KeyName,
        body: &[u8],
        count: u16,
        entropy: &mut dyn Entropy,
    ) -> Result<Vec<u8>, EncodeError> {
        let reference = An::new("1").map_err(|_| invalid("control_reference"))?;
        let head = HnshkV4 {
            profile: profile()?,
            function: SecurityFunction::Authentication,
            control_reference: reference.clone(),
            area: SecurityArea::HeadAndData,
            role: SecurityRole::Issuer,
            identification: self.identification(),
            reference_number: num(1, "reference_number")?,
            timestamp: timestamp(),
            hash: HashAlgorithm { usage: code(1)?, algorithm: code(6)?, parameter_kind: code(1)?, parameter: None },
            signature: SignatureAlgorithm { usage: code(6)?, algorithm: code(10)?, mode: code(19)? },
            key: name.clone(),
            certificate: None,
        };
        let mut content = codec::to_bytes(&head, 2, None)?;
        content.extend_from_slice(body);
        let mut signature = key.sign(&content, entropy).map_err(|_| invalid("signature"))?;
        if self.tamper == Some(Tamper::Signature) {
            flip(&mut signature);
        }
        let tail = HnshaV2 {
            control_reference: reference,
            validation: Some(Bin::new(signature).map_err(|_| invalid("validation"))?),
            user_signature: None,
        };
        content.extend_from_slice(&codec::to_bytes(&tail, count.saturating_add(3), None)?);
        Ok(content)
    }

    /// The encryption envelope around `content` (HBCI B.5.3, B.5.4).
    fn encrypt(
        &self,
        header: MessageHeader,
        key: &PublicKey,
        name: &KeyName,
        content: &[u8],
        count: u16,
        entropy: &mut dyn Entropy,
    ) -> Result<Vec<u8>, EncodeError> {
        let mut raw = [0; SessionKey::LEN];
        entropy.fill(&mut raw).map_err(|_| invalid("session key"))?;
        let session = SessionKey::from_bytes(raw);
        let mut encrypted_key = self.crypto.encrypt_session_key(key, &session).map_err(|_| invalid("session key"))?;
        let mut ciphertext = self.crypto.encrypt(&session, content).map_err(|_| invalid("data"))?;
        match self.tamper {
            Some(Tamper::SessionKey) => flip(&mut encrypted_key),
            Some(Tamper::Ciphertext) => flip(&mut ciphertext),
            _ => {}
        }
        let head = HnvskV3 {
            profile: profile()?,
            function: SecurityFunction::Encryption,
            role: SecurityRole::Issuer,
            identification: self.identification(),
            timestamp: timestamp(),
            encryption: EncryptionAlgorithm {
                usage: code(2)?,
                mode: code(2)?,
                algorithm: code(14)?,
                key: Bin::new(encrypted_key).map_err(|_| invalid("session key"))?,
                key_kind: code(6)?,
                iv_kind: code(1)?,
                iv: None,
            },
            key: name.clone(),
            compression: Compression::None,
            certificate: None,
        };
        let mut message = MessageBuilder::encrypted(header, head);
        message.push_encrypted(&ciphertext, count)?;
        message.finish()
    }

    /// The bank as message receiver's party, with the customer's system id
    /// (HBCI D "Bezeichner für Sicherheitspartei": 2 when the bank sends).
    fn identification(&self) -> SecurityIdentification {
        SecurityIdentification { party: SecurityParty::Receiver, cid: None, party_id: self.system_id.clone() }
    }
}

/// A key name at `bank` (HBCI D "Schlüsselname").
pub(crate) fn key_name(bank: &BankCode, holder: &UserId, kind: KeyKind, id: KeyId) -> Result<KeyName, EncodeError> {
    Ok(KeyName {
        bank: super::super::server::parameters::kik(bank)?,
        user: holder.clone(),
        kind,
        number: num(u64::from(id.number()), "key number")?,
        version: num(u64::from(id.version()), "key version")?,
    })
}

/// Changes one byte in the middle of `bytes`.
fn flip(bytes: &mut [u8]) {
    let middle = bytes.len() / 2;
    if let Some(byte) = bytes.get_mut(middle) {
        *byte ^= 0x5A;
    }
}

fn timestamp() -> SecurityTimestamp {
    let now = fixtures::now();
    SecurityTimestamp { kind: TimestampKind::Security, date: Some(now.date()), time: Some(now.time()) }
}

/// An algorithm code of RAH-10 (HBCI D).
pub(crate) fn code(value: u16) -> Result<AlgorithmCode, EncodeError> {
    AlgorithmCode::new(value).map_err(|_| invalid("algorithm"))
}

fn num<const N: usize>(value: u64, field: &'static str) -> Result<Num<N>, EncodeError> {
    Num::new(value).map_err(|_| invalid(field))
}

fn invalid(field: &'static str) -> EncodeError {
    EncodeError::Invalid { field }
}
