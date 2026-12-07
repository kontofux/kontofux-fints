//! RAH-10 at the mock bank: the bank's side of key-file security (HBCI B,
//! Formals C.1.3), with a scenario's [`Scenario::rah`].
//!
//! The testkit has no cryptography of its own: the bank's private keys and
//! the primitives come from the test, through the core's traits
//! ([`Cryptography`], [`PrivateKey`]); `kontofux-fints-keys` provides them.
//! So the testkit stays free of RSA, and a test can hand the bank keys made
//! for it (synthetic fixtures, never a real bank's).
//!
//! What the bank does with RAH-10:
//!
//! - offer `RAH:10` next to PIN/TAN in its parameter data (`HISHV`,
//!   Formals D.4), so one bank serves key and PIN/TAN accesses;
//! - answer the first key request (HBCI B.6.2.2) with `HIISA` for its
//!   encryption key and, if it signs, its signing key, signing that answer;
//! - accept the first submission (B.6.2.3): verify its signature with the
//!   submitted signing key, answer `3310` (INI letter required) or `0020`
//!   (activated, without a letter) as the scenario says;
//! - open every customer message (decrypt the session key with its
//!   encryption key, decrypt, verify the signature with the user's key,
//!   check the signature id against double submission, HBCI B.4) and seal
//!   every answer (sign with its signing key, encrypt for the user's key
//!   that the request's signature head names);
//! - synchronise the system id and the signature id (Formals C.8);
//! - change the user's keys (B.6.2.1) and answer already with the new ones;
//! - lock (B.6.2.4): confirm with `HISSP` in a signed, unencrypted answer
//!   and refuse every later signed message;
//! - roll its encryption key over ([`RahBank::new_encryption_key`]):
//!   announce the new key with `HIISA` in the answer to an initialisation
//!   that names the old one, and accept the old one until it is retired
//!   ([`RahBank::retire_previous_key`]), then answer 9030 "Fehler bei
//!   Entschlüsselung" in clear text (B.3.1.1.3);
//! - [`Tamper`] with an answer, to test that the client refuses it.

pub(crate) mod envelope;
pub(crate) mod keys;
pub(crate) mod server;

use std::fmt;
use std::sync::Arc;

use kontofux_fints::rah::{
    BankKey, BankKeys, CryptoError, Cryptography, KeyHash, KeyId, LockReason, PrivateKey, PublicKey, SignatureId,
};
use kontofux_fints::types::UserId;

use super::MockBank;
use super::fault::At;
use super::scenario::Scenario;

/// The Benutzerkennung in the mock bank's key names (HIISA, HBCI B.6.1.3).
pub const BANK_KEY_HOLDER: &str = "testkit-bank";

/// One private key of the bank with its name.
#[derive(Clone)]
pub struct BankKeyPair {
    pub(crate) id: KeyId,
    pub(crate) key: Arc<dyn PrivateKey>,
}

impl BankKeyPair {
    /// `key`, named [`KeyId::FIRST`].
    pub fn new(key: Arc<dyn PrivateKey>) -> Self {
        Self { id: KeyId::FIRST, key }
    }

    /// The same key under another number and version.
    #[must_use]
    pub fn with_id(mut self, id: KeyId) -> Self {
        self.id = id;
        self
    }

    /// The public half, as the bank delivers it.
    pub fn public(&self) -> BankKey {
        // The constant is a valid user id; the test user's id stands in
        // should it ever stop being one.
        let holder = UserId::new(BANK_KEY_HOLDER).unwrap_or_else(|_| crate::fixtures::user());
        BankKey::new(self.id, holder, self.key.public_key().clone())
    }
}

impl fmt::Debug for BankKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BankKeyPair").field("id", &self.id).field("key", self.key.public_key()).finish()
    }
}

/// How the bank spoils an answer, to test that the client refuses it and
/// applies nothing of it (HBCI B.5, B.2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tamper {
    /// One byte of the signature in `HNSHA` is changed.
    Signature,
    /// One byte of the encrypted data in `HNVSD` is changed.
    Ciphertext,
    /// One byte of the encrypted session key in `HNVSK` is changed.
    SessionKey,
    /// The answer is sent without signature head and tail, as by a bank
    /// that does not sign.
    StripSignature,
    /// The answer is signed with another key than the bank's signing key
    /// (the bank's encryption key stands in for a stranger's).
    ForeignSignature,
}

/// The mock bank's RAH-10 side: its keys and how it behaves.
#[derive(Clone)]
pub struct RahBank {
    pub(crate) crypto: Arc<dyn Cryptography>,
    pub(crate) encryption: BankKeyPair,
    /// The encryption key before a rollover, accepted until retired.
    pub(crate) previous: Option<BankKeyPair>,
    pub(crate) retired: bool,
    pub(crate) signing: Option<BankKeyPair>,
    pub(crate) letter_required: bool,
    /// The user's current public keys (signing, encryption) and their names.
    pub(crate) user_keys: Option<(PublicKey, PublicKey)>,
    pub(crate) user_key_ids: (KeyId, KeyId),
    pub(crate) tampering: Vec<(At, Tamper)>,
    /// Which of `tampering` happened.
    pub(crate) tampered: Vec<usize>,
    /// The user's keys are locked (HBCI B.3.2).
    pub(crate) locked: bool,
    /// Where the signature ids of the user's current keys start in the
    /// ledger: a key change starts them over (HBCI B.3.1.1.3).
    pub(crate) epoch: usize,
    pub(crate) ledger: RahLedger,
}

impl RahBank {
    /// A bank that encrypts for the user with RAH-10 and decrypts with
    /// `encryption`, does not sign its messages, requires the INI letter and
    /// knows no keys of the user yet.
    pub fn new(crypto: Arc<dyn Cryptography>, encryption: Arc<dyn PrivateKey>) -> Self {
        Self {
            crypto,
            encryption: BankKeyPair::new(encryption),
            previous: None,
            retired: false,
            signing: None,
            letter_required: true,
            user_keys: None,
            user_key_ids: (KeyId::FIRST, KeyId::FIRST),
            tampering: Vec::new(),
            tampered: Vec::new(),
            locked: false,
            epoch: 0,
            ledger: RahLedger::default(),
        }
    }

    /// The bank signs its messages with `key` (HBCI B.4: optional for a
    /// bank).
    #[must_use]
    pub fn signing(mut self, key: Arc<dyn PrivateKey>) -> Self {
        self.signing = Some(BankKeyPair::new(key));
        self
    }

    /// The bank's keys under other names than [`KeyId::FIRST`].
    #[must_use]
    pub fn key_ids(mut self, encryption: KeyId, signing: KeyId) -> Self {
        self.encryption = self.encryption.with_id(encryption);
        self.signing = self.signing.map(|pair| pair.with_id(signing));
        self
    }

    /// Whether the first submission needs the INI letter (`3310`, the
    /// default) or the bank activates the keys at once (`3320` and `0020`).
    #[must_use]
    pub fn letter_required(mut self, required: bool) -> Self {
        self.letter_required = required;
        self
    }

    /// The user's keys are known and active already: the first
    /// initialisation happened before the test.
    #[must_use]
    pub fn user_keys(mut self, signing: PublicKey, encryption: PublicKey) -> Self {
        self.user_keys = Some((signing, encryption));
        self.ledger.active = true;
        self
    }

    /// The bank rolled its encryption key over to `key`, named `id` (a
    /// higher version than the current one): it announces the new key with
    /// `HIISA` in the answer to an initialisation whose `HKISA` names the
    /// old one, and still accepts messages encrypted for the old key (HBCI
    /// B.3.1.1.3). [`RahBank::bank_keys`] then shows the new key.
    #[must_use]
    pub fn new_encryption_key(mut self, key: Arc<dyn PrivateKey>, id: KeyId) -> Self {
        let previous = std::mem::replace(&mut self.encryption, BankKeyPair::new(key).with_id(id));
        self.previous = Some(previous);
        self
    }

    /// The bank no longer holds its encryption key from before
    /// [`RahBank::new_encryption_key`]: a message encrypted for it is
    /// answered with 9030 "Fehler bei Entschlüsselung" in clear text (HBCI
    /// B.3.1.1.3).
    #[must_use]
    pub fn retire_previous_key(mut self) -> Self {
        self.retired = true;
        self
    }

    /// The bank spoils its answer to the message that fits `at` as
    /// `tamper` says. Once per entry.
    #[must_use]
    pub fn tamper(mut self, at: At, tamper: Tamper) -> Self {
        self.tampering.push((at, tamper));
        self
    }

    /// The bank's public keys, as its `HIISA` delivers them.
    pub fn bank_keys(&self) -> BankKeys {
        BankKeys::new(self.encryption.public(), self.signing.as_ref().map(BankKeyPair::public))
    }

    /// The hash value the bank's INI letter prints (HBCI B.3.1.1.2): that of
    /// its signing key if it signs, else of its encryption key.
    pub fn letter_hash(&self) -> Result<KeyHash, CryptoError> {
        self.bank_keys().letter_key().key().hash(self.crypto.as_ref())
    }
}

impl fmt::Debug for RahBank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RahBank")
            .field("encryption", &self.encryption)
            .field("signing", &self.signing)
            .field("previous", &self.previous)
            .field("retired", &self.retired)
            .field("letter_required", &self.letter_required)
            .field("user_keys", &self.user_keys.is_some())
            .field("tampering", &self.tampering)
            .finish_non_exhaustive()
    }
}

/// Banks compare by their public side: the keys' names and public halves
/// and the behaviour.
impl PartialEq for RahBank {
    fn eq(&self, other: &Self) -> bool {
        let previous = |bank: &Self| bank.previous.as_ref().map(BankKeyPair::public);
        self.bank_keys() == other.bank_keys()
            && previous(self) == previous(other)
            && self.retired == other.retired
            && self.letter_required == other.letter_required
            && self.user_keys == other.user_keys
            && self.user_key_ids == other.user_key_ids
            && self.tampering == other.tampering
            && self.tampered == other.tampered
            && self.locked == other.locked
            && self.epoch == other.epoch
            && self.ledger == other.ledger
    }
}

impl Eq for RahBank {}

/// What the bank saw and did with RAH-10.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RahLedger {
    pub(crate) submitted: Vec<PublicKey>,
    pub(crate) active: bool,
    pub(crate) changes: u32,
    pub(crate) locks: Vec<LockReason>,
    pub(crate) signature_ids: Vec<SignatureId>,
    pub(crate) refused_signatures: u32,
}

impl RahLedger {
    /// The user's public keys the bank received in first submissions and
    /// key changes, in order (signing key first in each message).
    pub fn submitted_keys(&self) -> &[PublicKey] {
        &self.submitted
    }

    /// Whether the bank considers the user's current keys active.
    pub fn keys_active(&self) -> bool {
        self.active
    }

    /// How many key changes the bank carried out.
    pub fn key_changes(&self) -> u32 {
        self.changes
    }

    /// The locks the bank confirmed.
    pub fn locks(&self) -> &[LockReason] {
        &self.locks
    }

    /// The signature ids of the signed messages the bank accepted, in order
    /// of arrival (HBCI B.4).
    pub fn signature_ids(&self) -> &[SignatureId] {
        &self.signature_ids
    }

    /// How many customer messages the bank refused because their signature
    /// did not verify.
    pub fn refused_signatures(&self) -> u32 {
        self.refused_signatures
    }
}

impl Scenario {
    /// The bank offers RAH-10 with `bank`'s keys and behaviour, next to
    /// PIN/TAN (see the module documentation).
    #[must_use]
    pub fn rah(mut self, bank: RahBank) -> Self {
        self.rah = Some(bank);
        self
    }
}

impl MockBank {
    /// What the bank saw and did with RAH-10; `None` without
    /// [`Scenario::rah`].
    pub fn rah(&self) -> Option<RahLedger> {
        let bank = self.bank.lock();
        bank.scenario.rah.as_ref().map(|rah| rah.ledger.clone())
    }
}
