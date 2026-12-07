//! The opaque parameter types of [`Mechanism`]: the body to seal, what
//! the mechanism needs to know about its message, the sealed message, and
//! the content of an opened bank message; and how a key mechanism seals
//! and judges messages (docs/ARCHITECTURE.md §6).

use std::fmt;

use zeroize::{Zeroize, Zeroizing};

use super::{FIRST_BODY_SEGMENT, SecurityError};
use crate::env::Env;
use crate::types::{BankCode, DialogId, SystemId, UserId};
use crate::v3::segment::EncodeError;
use crate::v3::segment::element::An;

#[cfg(doc)]
use super::Mechanism;
#[cfg(doc)]
use crate::v3::message::Frame;

/// The serialised order segments of one message, before sealing: numbered
/// from 3 on, because the signature head is segment 2.
///
/// Opaque while [`Mechanism`] is sealed: only the engine creates it. The
/// segments hold the order: `Debug` prints their size only.
pub struct Body<'a> {
    segments: &'a [u8],
    count: u16,
}

impl fmt::Debug for Body<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Body").field("len", &self.segments.len()).finish()
    }
}

impl<'a> Body<'a> {
    /// `count` segments, numbered from 3 on.
    pub(crate) fn new(segments: &'a [u8], count: u16) -> Self {
        Self { segments, count }
    }

    /// The serialised segments.
    pub fn as_bytes(&self) -> &[u8] {
        self.segments
    }

    /// The number of segments.
    pub fn count(&self) -> u16 {
        self.count
    }
}

/// What a mechanism needs to know about the message it seals: dialog,
/// message number, user, system id.
///
/// Opaque while [`Mechanism`] is sealed: only the engine creates it. It
/// names the user: `Debug` prints the message's place in its dialog only.
pub struct SealMeta {
    pub(crate) protocol: u16,
    pub(crate) dialog: DialogId,
    pub(crate) message_number: u16,
    pub(crate) bank: BankCode,
    pub(crate) user: UserId,
    /// `None` during a synchronisation: the envelope then names system id
    /// `0` (Formals C.8).
    pub(crate) system_id: Option<SystemId>,
    /// How a key mechanism seals the message; PIN/TAN signs every one.
    pub(crate) sealing: Sealing,
}

/// How a key mechanism seals a message (HBCI B.6.2, Formals C.8). PIN/TAN
/// ignores it: every PIN/TAN message carries the PIN.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Sealing {
    /// Signed with the next signature id of the medium, and encrypted.
    #[default]
    Signed,
    /// Encrypted, not signed: the dialog end after the first submission of
    /// the user's keys, which are not active yet, and after a lock, which
    /// made them invalid (HBCI B.6.2.3 a), B.6.2.4 a); Formals I.2.7, I.2.8).
    Unsigned,
    /// Signed with the reserved signature id `9999999999999999`, which takes
    /// no id from the medium: the messages of a signature-id
    /// synchronisation (Formals C.8).
    ReservedId,
    /// Signed with the medium's *staged* signing key and the reserved
    /// signature id: the signature-id synchronisation that probes whether
    /// the bank took a key change already (HBCI B.6.2.1 Hinweis: "einen
    /// neuen Dialog … auf Basis eines anderen Schlüsselpaares").
    Probe,
}

impl Sealing {
    /// Whether the message carries a signature head and tail.
    pub(crate) fn signs(self) -> bool {
        self != Self::Unsigned
    }

    /// The number of the first order segment: 3 after a signature head, 2
    /// without one (Formals B.5.1, B.8).
    pub(crate) fn first_body_segment(self) -> u16 {
        if self.signs() { FIRST_BODY_SEGMENT } else { FIRST_BODY_SEGMENT - 1 }
    }
}

/// How far a bank message without encryption envelope can be trusted, as
/// the mechanism of the dialog judges it (Formals B.7.6, C.1.3; HBCI B.3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClearText {
    /// PIN/TAN: no message is authenticated on protocol level; one in clear
    /// text is read as it is (Formals B.7.6).
    Plain,
    /// A key mechanism: signed with the bank's trusted signing key.
    Authentic,
    /// A key mechanism with a bank that does not sign (HBCI B.4: the bank's
    /// signature is optional). Nothing vouches for a message in clear text:
    /// only TLS protects it.
    BankDoesNotSign,
    /// A key mechanism: unsigned although the bank signs. It can end a
    /// dialog with failure codes, nothing more.
    Unauthenticated,
}

impl fmt::Debug for SealMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SealMeta")
            .field("dialog", &self.dialog)
            .field("message_number", &self.message_number)
            .finish_non_exhaustive()
    }
}

impl SealMeta {
    /// The number of the message in its dialog.
    pub fn message_number(&self) -> u16 {
        self.message_number
    }
}

/// A sealed message: head, security envelope around the order segments,
/// and tail, ready to be sent.
///
/// May contain the PIN: the bytes are erased when the value is dropped and
/// are not part of its `Debug` output.
pub struct SealedBody {
    bytes: Vec<u8>,
}

impl Drop for SealedBody {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}

impl SealedBody {
    /// The message a mechanism sealed.
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    /// The serialised message.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The message, for the request that carries it. The caller owns its
    /// erasure.
    pub(crate) fn into_bytes(mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }
}

impl fmt::Debug for SealedBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SealedBody").field("len", &self.bytes.len()).finish()
    }
}

/// The content of an opened bank message: the serialised segments that
/// were inside the envelope. It holds the bank's data about the user:
/// `Debug` prints its size only.
///
/// PIN/TAN borrows them from the message, where they are in clear text. A
/// mechanism that decrypts owns them, and erases them when the value is
/// dropped; the engine keeps the value alive while it reads the segments
/// ([`Frame::contents`]), so either fits.
pub struct Opened<'a> {
    segments: Content<'a>,
}

/// The segments of an opened envelope: in the message, or decrypted.
enum Content<'a> {
    Borrowed(&'a [u8]),
    Owned(Zeroizing<Vec<u8>>),
}

impl fmt::Debug for Opened<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened").field("len", &self.as_bytes().len()).finish()
    }
}

impl<'a> Opened<'a> {
    /// Segments in clear text inside the message.
    pub(crate) fn borrowed(segments: &'a [u8]) -> Self {
        Self { segments: Content::Borrowed(segments) }
    }

    /// Decrypted segments.
    pub(crate) fn owned(segments: Zeroizing<Vec<u8>>) -> Self {
        Self { segments: Content::Owned(segments) }
    }

    /// The serialised segments that were inside the envelope.
    pub fn as_bytes(&self) -> &[u8] {
        match &self.segments {
            Content::Borrowed(segments) => segments,
            Content::Owned(segments) => segments,
        }
    }
}

/// The control reference ("Sicherheitskontrollreferenz", `an ..14`, HBCI
/// D) that links signature head and tail: `1 +` the big-endian `u32` of
/// four entropy bytes, never `0`.
pub(crate) fn control_reference(env: &mut Env<'_>) -> Result<An<14>, SecurityError> {
    let mut bytes = [0; 4];
    env.entropy.fill(&mut bytes)?;
    let value = u64::from(u32::from_be_bytes(bytes)) + 1;
    An::new(&value.to_string()).map_err(|_| SecurityError::Encode(EncodeError::Invalid { field: "control_reference" }))
}
