//! Opening the bank's RAH-10 answers (`Transmit::receive` with key
//! credentials): the encryption envelope, the bank's signature, the
//! judgement of answers in clear text and the bank keys of the first key
//! request, with arbitrary bank bytes (HBCI B.5, B.6.2; Formals C.1.3).
//!
//! The cryptography is a transparent stand-in, as in the core's conformance
//! tests: "encryption" is the identity, the session key is zero-padded
//! without RSA, a "signature" is the signer's tag and a checksum. What is
//! fuzzed is therefore the protocol around the primitives, which the
//! stand-in leaves intact; the primitives have known-answer tests in
//! `kontofux-fints-keys`.

use std::error::Error;
use std::sync::{Arc, OnceLock};

use kontofux_fints::dialog::{Anonymous, Authenticated, Dialog};
use kontofux_fints::env::Entropy;
use kontofux_fints::rah::{
    BankKey, BankKeys, CryptoError, Cryptography, KeyId, KeyOwner, PrivateKey, PublicKey, SecurityMedium, SessionKey,
    UserKey, VerifiedBankKeys,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{BankCode, DialogId, SystemId, UserId};
use kontofux_fints::v3::message::{MessageBuilder, MessageHeader};
use kontofux_fints::v3::segment::admin::MessageReference;
use kontofux_fints::v3::segment::element::{An, Bin, Country, Num};
use kontofux_fints::v3::segment::group::Kik;
use kontofux_fints::v3::segment::security::{
    AlgorithmCode, Compression, EncryptionAlgorithm, HnvskV3, KeyKind, KeyName, Profile, SecurityFunction,
    SecurityIdentification, SecurityMethodCode, SecurityParty, SecurityRole, SecurityTimestamp, TimestampKind,
};
use zeroize::Zeroizing;

use crate::world::{SequenceEntropy, date, env, setup};

/// The length of every stand-in key, in bytes (2048 bits).
const KEY_LEN: usize = 256;
/// The tags of the keys: the user's signing and encryption key, the bank's
/// encryption and signing key.
const USER_SIGNING: u8 = 1;
const USER_ENCRYPTION: u8 = 2;
const BANK_ENCRYPTION: u8 = 3;
const BANK_SIGNING: u8 = 4;

/// The answers whose opening is fuzzed. The selector picks one (modulo the
/// count).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The answer to a login, from a bank that signs: encrypted and signed.
    SignedLogin,
    /// The answer to a login, from a bank without signing key: encrypted.
    UnsignedLogin,
    /// The answer to the first request of the bank's keys: in clear text,
    /// signed, with `HIISA` [HBCI B.6.2.2].
    KeyRequest,
}

impl Stage {
    /// Every stage.
    pub const ALL: [Self; 3] = [Self::SignedLogin, Self::UnsignedLogin, Self::KeyRequest];

    /// The stage of a selector.
    pub fn of(selector: u8) -> Self {
        Self::ALL[usize::from(selector) % Self::ALL.len()]
    }

    /// A well-formed answer of this stage: the base of a patch and the seed
    /// of the corpus.
    pub fn golden_answer(self) -> &'static [u8] {
        static ANSWERS: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
        let answers = ANSWERS.get_or_init(|| {
            [login_answer(true), login_answer(false), key_answer()].map(|answer| answer.expect("a golden answer"))
        });
        match self {
            Self::SignedLogin => &answers[0],
            Self::UnsignedLogin => &answers[1],
            Self::KeyRequest => &answers[2],
        }
    }

    /// Builds the request of this stage and feeds `answer` to it. Whatever
    /// the engine makes of the answer is fine; it must not panic. On
    /// success the state must persist and load again. Returns whether
    /// `receive` accepted the answer.
    pub fn run(self, answer: &[u8]) -> bool {
        let mut entropy = SequenceEntropy::default();
        let (accepted, state) = match self {
            Self::SignedLogin | Self::UnsignedLogin => {
                let mut state = crate::engine::synchronised(912);
                let credentials = Credentials::key(medium(self == Self::SignedLogin));
                let transmit = Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy))
                    .expect("login");
                (transmit.receive(answer, &credentials, &mut state, &mut env(&mut entropy)).is_ok(), state)
            }
            Self::KeyRequest => {
                let mut state = AccessState::new();
                let transmit =
                    Dialog::<Anonymous>::request_bank_keys(&setup(), &state, &mut env(&mut entropy)).expect("request");
                (transmit.receive(answer, (), &mut state, &mut env(&mut entropy)).is_ok(), state)
            }
        };
        if accepted {
            crate::persisted::assert_state_round_trip(&state.to_bytes());
        }
        accepted
    }
}

/// The user's medium with the stand-in keys and the bank's keys (with a
/// signing key if `signs`).
fn medium(signs: bool) -> Arc<SecurityMedium> {
    let owner = KeyOwner::new(bank(), UserId::new("testuser").expect("user"));
    let signing = UserKey::new(KeyId::FIRST, Arc::new(StandInKey::new(USER_SIGNING)));
    let encryption = UserKey::new(KeyId::FIRST, Arc::new(StandInKey::new(USER_ENCRYPTION)));
    let medium = SecurityMedium::new(owner, Arc::new(StandIn), signing, encryption);
    Arc::new(medium.with_bank_keys(VerifiedBankKeys::from_trusted_storage(bank_keys(signs))))
}

fn bank() -> BankCode {
    BankCode::germany("12345678").expect("bank code")
}

fn bank_keys(signs: bool) -> BankKeys {
    let holder = UserId::new("bankkeys").expect("holder");
    let encryption = BankKey::new(KeyId::FIRST, holder.clone(), public_key(BANK_ENCRYPTION));
    BankKeys::new(encryption, signs.then(|| BankKey::new(KeyId::FIRST, holder, public_key(BANK_SIGNING))))
}

/// A stand-in public key of 2048 bits that carries `tag` in its second byte.
fn public_key(tag: u8) -> PublicKey {
    let mut modulus = vec![0; KEY_LEN];
    modulus[0] = 0xC0;
    modulus[1] = tag;
    modulus[KEY_LEN - 1] = 0x01;
    PublicKey::new(&modulus, &[0x01, 0x00, 0x01]).expect("key")
}

/// An order-sensitive checksum: FNV-1a.
fn checksum(data: &[u8]) -> [u8; 8] {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash.to_be_bytes()
}

/// The stand-in signature of `signed` by the key tagged `tag`.
fn signature(tag: u8, signed: &[u8]) -> Vec<u8> {
    let mut signature = vec![tag];
    signature.extend_from_slice(&checksum(signed));
    signature.resize(KEY_LEN, 0);
    signature
}

/// The stand-in primitives (not cryptography).
#[derive(Debug)]
struct StandIn;

impl Cryptography for StandIn {
    fn sha256(&self, data: &[u8]) -> [u8; 32] {
        let mut digest = [0; 32];
        digest[..8].copy_from_slice(&checksum(data));
        digest
    }

    fn verify(&self, key: &PublicKey, signed: &[u8], signature: &[u8]) -> Result<(), CryptoError> {
        let expected = self::signature(key.modulus()[1], signed);
        if signature == expected.as_slice() { Ok(()) } else { Err(CryptoError::Failed) }
    }

    fn new_session_key(&self) -> Result<SessionKey, CryptoError> {
        Ok(SessionKey::from_bytes([0x5A; SessionKey::LEN]))
    }

    fn encrypt_session_key(&self, key: &PublicKey, session_key: &SessionKey) -> Result<Vec<u8>, CryptoError> {
        let mut encrypted = vec![0; key.len() - SessionKey::LEN];
        encrypted.extend_from_slice(session_key.as_bytes());
        Ok(encrypted)
    }

    fn encrypt(&self, _session_key: &SessionKey, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        Ok(plaintext.to_vec())
    }

    fn decrypt(&self, _session_key: &SessionKey, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        Ok(Zeroizing::new(ciphertext.to_vec()))
    }
}

/// A stand-in private key.
#[derive(Debug)]
struct StandInKey {
    tag: u8,
    public: PublicKey,
}

impl StandInKey {
    fn new(tag: u8) -> Self {
        Self { tag, public: public_key(tag) }
    }
}

impl PrivateKey for StandInKey {
    fn public_key(&self) -> &PublicKey {
        &self.public
    }

    fn sign(&self, signed: &[u8], entropy: &mut dyn Entropy) -> Result<Vec<u8>, CryptoError> {
        let mut salt = [0; 32];
        entropy.fill(&mut salt)?;
        Ok(signature(self.tag, signed))
    }

    fn decrypt_session_key(&self, encrypted: &[u8]) -> Result<SessionKey, CryptoError> {
        let split = encrypted.len().checked_sub(SessionKey::LEN).ok_or(CryptoError::Failed)?;
        let (padding, key) = encrypted.split_at(split);
        if encrypted.len() != KEY_LEN || padding.iter().any(|byte| *byte != 0) {
            return Err(CryptoError::Failed);
        }
        Ok(SessionKey::from_bytes(key.try_into().map_err(|_| CryptoError::Failed)?))
    }
}

/// The head of a bank message answering message 1 of dialog `0`.
fn header() -> Result<MessageHeader, Box<dyn Error>> {
    Ok(MessageHeader {
        protocol: 300,
        dialog_id: DialogId::new("DIALOG0002")?,
        number: 1,
        reference: Some(MessageReference { dialog_id: DialogId::new("0")?, number: Num::new(1)? }),
    })
}

/// `segments` (`count` of them, numbered from 3), signed by the bank as
/// segments 2 and `3 + count` [HBCI B.5].
fn signed(segments: &[u8], count: u16) -> Vec<u8> {
    let mut content =
        b"HNSHK:2:4+RAH:10+2+4711+1+1+2::0+1+1:20261204:120000+1:6:1+6:10:19+280:12345678:bankkeys:S:1:1'".to_vec();
    content.extend_from_slice(segments);
    let signature = signature(BANK_SIGNING, &content);
    content.extend_from_slice(format!("HNSHA:{}:2+4711+@{}@", 3 + count, signature.len()).as_bytes());
    content.extend_from_slice(&signature);
    content.push(b'\'');
    content
}

/// The bank's encryption head for the user's encryption key `1:1`, with
/// the stand-in's session key.
fn encryption_head() -> Result<HnvskV3, Box<dyn Error>> {
    let mut session_key = vec![0; KEY_LEN - SessionKey::LEN];
    session_key.extend_from_slice(&[0x5A; SessionKey::LEN]);
    let code = |value: u16| AlgorithmCode::new(value);
    Ok(HnvskV3 {
        profile: Profile { method: SecurityMethodCode::Rah, version: Num::new(10)? },
        function: SecurityFunction::Encryption,
        role: SecurityRole::Issuer,
        identification: SecurityIdentification {
            party: SecurityParty::Receiver,
            cid: None,
            party_id: Some(SystemId::new("0")?),
        },
        timestamp: SecurityTimestamp { kind: TimestampKind::Security, date: Some(date(2026, 12, 4)), time: None },
        encryption: EncryptionAlgorithm {
            usage: code(2)?,
            mode: code(2)?,
            algorithm: code(14)?,
            key: Bin::new(session_key)?,
            key_kind: code(6)?,
            iv_kind: code(1)?,
            iv: None,
        },
        key: KeyName {
            bank: Kik { country: Country::new(280)?, code: Some(An::new("12345678")?) },
            user: UserId::new("testuser")?,
            kind: KeyKind::Encryption,
            number: Num::new(1)?,
            version: Num::new(1)?,
        },
        compression: Compression::None,
        certificate: None,
    })
}

/// The answer to a login: encrypted for the user's key `1:1`, signed if the
/// bank signs.
fn login_answer(signs: bool) -> Result<Vec<u8>, Box<dyn Error>> {
    let (content, count) = match signs {
        true => (signed(b"HIRMG:3:2+0010::Nachricht entgegengenommen.'", 1), 3),
        false => (b"HIRMG:2:2+0010::Nachricht entgegengenommen.'".to_vec(), 1),
    };
    let mut message = MessageBuilder::encrypted(header()?, encryption_head()?);
    message.push_encrypted(&content, count)?;
    Ok(message.finish()?)
}

/// `HIISA` numbered `number` with the bank's key of `kind` [HBCI B.6.1.3],
/// answering the request's `HKISA` numbered `reference`.
fn hiisa(number: u16, reference: u16, kind: char, usage: u8, mode: u8, tag: u8) -> Vec<u8> {
    let mut segment = format!(
        "HIISA:{number}:3:{reference}+1+0+1+224+280:12345678:bankkeys:{kind}:1:1+{usage}:{mode}:10:@{KEY_LEN}@"
    )
    .into_bytes();
    segment.extend_from_slice(public_key(tag).modulus());
    segment.extend_from_slice(b":12:@3@\x01\x00\x01:13'");
    segment
}

/// The answer to the first key request: in clear text, signed, with the
/// bank's signing and encryption key [HBCI B.6.2.2 b)].
fn key_answer() -> Result<Vec<u8>, Box<dyn Error>> {
    let mut segments = b"HIRMG:3:2+0020::Auftrag ausgefuehrt.'".to_vec();
    segments.extend(hiisa(4, 4, 'S', 6, 19, BANK_SIGNING));
    segments.extend(hiisa(5, 5, 'V', 5, 2, BANK_ENCRYPTION));
    let mut message = MessageBuilder::new(header()?);
    message.push_encoded(&signed(&segments, 3), 5)?;
    Ok(message.finish()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_golden_answer_is_accepted() {
        for stage in Stage::ALL {
            assert!(stage.run(stage.golden_answer()), "{stage:?}");
        }
    }

    #[test]
    fn a_changed_answer_runs_without_panic_and_a_signed_one_is_refused() {
        for stage in Stage::ALL {
            let mut answer = stage.golden_answer().to_vec();
            let middle = answer.len() / 2;
            answer[middle] ^= 0x5A;
            // Only the bank's signature protects an answer [HBCI B.4]; the
            // keys of the first request are checked later, against the
            // bank's letter.
            let accepted = stage.run(&answer);
            assert!(!(stage == Stage::SignedLogin && accepted), "{stage:?}");
        }
    }
}
