//! [HBCI] RAH-10 with a software key: the security envelope of customer and
//! bank messages, the key-management messages and the medium's rules, as
//! the sans-IO engine writes and reads them.
//!
//! The cryptography is the transparent stand-in of
//! [`crate::support::rah`]: identity "encryption", zero-padded session keys
//! without RSA, checksum "signatures". What is checked here is therefore the
//! protocol, byte for byte: which segments, which values, which bytes are
//! signed, which key is named, what the entropy is used for, and what is
//! refused. The primitives themselves have known-answer tests in
//! `kontofux-fints-keys`.

mod credentials;
mod doubt;
mod management;
mod open;
mod probe;
mod recovery;
mod seal;
mod values;

use std::sync::Arc;

use kontofux_fints::compat::{Conformance, Deviations};
use kontofux_fints::limits::Limits;
use kontofux_fints::types::DialogId;
use kontofux_fints::v3::message::{self, MessageBuilder, MessageHeader};
use kontofux_fints::v3::segment::admin::MessageReference;
use kontofux_fints::v3::segment::element::{Bin, Num};
use kontofux_fints::v3::segment::security::{
    AlgorithmCode, Compression, EncryptionAlgorithm, HnvskV3, KeyKind, KeyName, Profile, SecurityFunction,
    SecurityIdentification, SecurityMethodCode, SecurityParty, SecurityRole,
};
use kontofux_fints::v3::segment::{DecodeCx, Segment};
use kontofux_fints::v3::wire::{RawValue, SegmentBuf};

use crate::support::envelope::timestamp;
use crate::support::fixture::{BANK_CODE, USER};
use crate::support::rah::{FakeCrypto, KEY_LEN, signature};
use crate::support::segments::{kik, num, system, user};

/// The stand-in cryptography, shared by keys and test.
pub(crate) fn crypto() -> Arc<FakeCrypto> {
    Arc::new(FakeCrypto::default())
}

/// `RAH:10` [HBCI B.1.5; D "Sicherheitsprofil"].
pub(crate) fn profile() -> Profile {
    Profile { method: SecurityMethodCode::Rah, version: num(10) }
}

pub(crate) fn code(value: u16) -> AlgorithmCode {
    AlgorithmCode::new(value).unwrap()
}

/// A key name `280:12345678:<holder>:<kind>:<number>:<version>`.
pub(crate) fn key_name(holder: &str, kind: KeyKind, number: u64, version: u64) -> KeyName {
    KeyName { bank: kik(BANK_CODE), user: user(holder), kind, number: num(number), version: num(version) }
}

/// A customer message with the RAH-10 envelope, taken apart: the encryption
/// head, and the content of `HNVSD`, which the stand-in leaves in clear.
pub(crate) struct Sealed {
    pub(crate) hnvsk: HnvskV3,
    pub(crate) inner: Vec<u8>,
    pub(crate) ids: Vec<String>,
}

impl Sealed {
    /// The segments of the content, each with its bytes.
    pub(crate) fn segments(&self) -> Vec<SegmentBuf> {
        let mut deviations = Deviations::new();
        let parsed = kontofux_fints::v3::wire::parse(&self.inner, &Limits::default(), &mut deviations).unwrap();
        parsed.segments().map(|segment| segment.to_owned_segment()).collect()
    }

    /// The ids of the content's segments, in order.
    pub(crate) fn inner_ids(&self) -> Vec<String> {
        self.segments().iter().map(|segment| segment.head().id.as_str().to_owned()).collect()
    }

    /// The content segment with id `id` (the first one).
    pub(crate) fn segment(&self, id: &str) -> SegmentBuf {
        self.segments().into_iter().find(|segment| segment.head().id.as_str() == id).unwrap()
    }

    /// The bytes the signature covers: from the signature head up to and
    /// excluding the signature tail [HBCI B.5, B.5.1 area 1].
    pub(crate) fn signed_part(&self) -> Vec<u8> {
        let tail = self.segments().iter().position(|segment| segment.head().id.as_str() == "HNSHA").unwrap();
        self.segments()[..tail].iter().flat_map(|segment| segment.as_bytes().to_vec()).collect()
    }
}

/// Takes a sealed customer message apart.
pub(crate) fn unseal(request: &[u8]) -> Sealed {
    let mut deviations = Deviations::new();
    let frame = message::read(request, &Limits::default(), &mut deviations).unwrap();
    assert!(frame.is_encrypted(), "the message has no envelope");
    let outer = frame.outer();
    let ids = outer.segments().map(|segment| segment.head().id.as_str().to_owned()).collect();
    let head = outer.segment(1).unwrap();
    let hnvsk = HnvskV3::decode(&head, &mut DecodeCx::new(Conformance::Strict, &mut deviations)).unwrap();
    let inner = match outer.segment(2).unwrap().de(2) {
        Some(RawValue::Binary(bytes)) => bytes.to_vec(),
        other => panic!("HNVSD holds {other:?}"),
    };
    Sealed { hnvsk, inner, ids }
}

/// The encryption head of a bank message for the user's encryption key
/// `<version>` [HBCI B.5.3]: party 2 (Message Receiver, HBCI D
/// "Bezeichner für Sicherheitspartei"), the session key zero-padded as the
/// stand-in "encrypts" it.
pub(crate) fn bank_hnvsk(user_key_version: u64, session_key: &[u8; 32]) -> HnvskV3 {
    let mut key = vec![0; KEY_LEN - 32];
    key.extend_from_slice(session_key);
    HnvskV3 {
        profile: profile(),
        function: SecurityFunction::Encryption,
        role: SecurityRole::Issuer,
        identification: SecurityIdentification {
            party: SecurityParty::Receiver,
            cid: None,
            party_id: Some(system(crate::support::fixture::SYSTEM_ID)),
        },
        timestamp: timestamp(),
        encryption: EncryptionAlgorithm {
            usage: code(2),
            mode: code(2),
            algorithm: code(14),
            key: Bin::new(key).unwrap(),
            key_kind: code(6),
            iv_kind: code(1),
            iv: None,
        },
        key: key_name(USER, KeyKind::Encryption, 1, user_key_version),
        compression: Compression::None,
        certificate: None,
    }
}

/// How the stand-in bank signs its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BankSignature {
    /// With the key tagged `tag`, named `1:1` [HBCI B.5.1].
    By(u8),
    /// Not at all: no signature head and tail.
    None,
}

/// A bank message of the stand-in bank.
pub(crate) struct Answer<'a> {
    /// The dialog id the bank assigned.
    pub(crate) dialog: &'a str,
    /// The number of the answered customer message (and of the answer).
    pub(crate) number: u16,
    /// The data segments, `{n}` standing for each one's number.
    pub(crate) content: Vec<Vec<u8>>,
    pub(crate) signature: BankSignature,
    /// The encryption head, or `None` for a message in clear text
    /// [Formals C.1.3].
    pub(crate) encryption: Option<HnvskV3>,
}

impl Answer<'_> {
    /// An encrypted answer to the first message of a dialog.
    pub(crate) fn first(content: &[&str], signature: BankSignature, encryption: HnvskV3) -> Self {
        let content = content.iter().map(|segment| segment.as_bytes().to_vec()).collect();
        Answer { dialog: "DIALOG0002", number: 1, content, signature, encryption: Some(encryption) }
    }

    /// The message.
    pub(crate) fn build(self) -> Vec<u8> {
        let reference = if self.number == 1 { "0" } else { self.dialog };
        let header = MessageHeader {
            protocol: 300,
            dialog_id: DialogId::new(self.dialog).unwrap(),
            number: self.number,
            reference: Some(MessageReference {
                dialog_id: DialogId::new(reference).unwrap(),
                number: Num::new(u64::from(self.number)).unwrap(),
            }),
        };
        let signed = matches!(self.signature, BankSignature::By(_));
        let first = if signed { 3 } else { 2 };
        let mut body = Vec::new();
        if signed {
            body.extend_from_slice(
                format!(
                    "HNSHK:2:4+RAH:10+2+4711+1+1+2::{}+1+1:20261204:120000+1:6:1+6:10:19+280:{BANK_CODE}:{}:S:1:1'",
                    crate::support::fixture::SYSTEM_ID,
                    crate::support::rah::BANK_HOLDER,
                )
                .as_bytes(),
            );
        }
        for (offset, segment) in self.content.iter().enumerate() {
            let number = (first + offset).to_string();
            let at = segment.windows(3).position(|window| window == b"{n}").expect("{n} in every segment");
            body.extend_from_slice(&segment[..at]);
            body.extend_from_slice(number.as_bytes());
            body.extend_from_slice(&segment[at + 3..]);
        }
        let mut count = u16::try_from(self.content.len()).unwrap();
        if let BankSignature::By(tag) = self.signature {
            let tail = first + self.content.len();
            let signature = signature(tag, &body, &[0xA5; 32]);
            body.extend_from_slice(format!("HNSHA:{tail}:2+4711+@{}@", signature.len()).as_bytes());
            body.extend_from_slice(&signature);
            body.push(b'\'');
            count += 2;
        }
        let mut message = match self.encryption {
            Some(head) => MessageBuilder::encrypted(header, head),
            None => MessageBuilder::new(header),
        };
        message.push_encoded(&body, count).unwrap();
        message.finish().unwrap()
    }
}

/// An encrypted answer to the first message of dialog `0`, as
/// [`Answer::first`] describes it.
pub(crate) fn bank_answer(content: &[&str], signature: BankSignature, hnvsk: HnvskV3) -> Vec<u8> {
    Answer::first(content, signature, hnvsk).build()
}
