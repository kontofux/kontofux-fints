//! Writing messages (Formals B.5, B.8).

use std::fmt;

use zeroize::Zeroize;

use super::{ENCRYPTED_DATA_NUMBER, ENCRYPTION_HEAD_NUMBER, MessageHeader};
use crate::compat::Deviations;
use crate::limits::Limits;
use crate::v3::segment::admin::{HnhbkV3, HnhbsV1, MessageSize};
use crate::v3::segment::element::Num;
use crate::v3::segment::security::{HnvsdV1, HnvskV3};
use crate::v3::segment::{EncodeError, Segment, codec};
use crate::v3::wire::{self, SegmentHead, Writer, reserve_erasing};

/// Writes one message in canonical form: head, numbered segments, tail.
///
/// The bytes may contain a PIN: they are erased when the builder is dropped
/// (also every intermediate buffer), and the caller owns the erasure of the
/// finished message.
pub struct MessageBuilder {
    header: MessageHeader,
    encryption: Option<HnvskV3>,
    body: Vec<u8>,
    next_number: u16,
}

impl fmt::Debug for MessageBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageBuilder")
            .field("header", &self.header)
            .field("encrypted", &self.encryption.is_some())
            .field("len", &self.body.len())
            .finish()
    }
}

impl Drop for MessageBuilder {
    fn drop(&mut self) {
        self.body.zeroize();
    }
}

impl MessageBuilder {
    /// A message without encryption envelope: anonymous dialogs (Formals C.5)
    /// and bank messages of the test kit.
    pub fn new(header: MessageHeader) -> Self {
        Self { header, encryption: None, body: Vec::new(), next_number: 2 }
    }

    /// A message whose segments go into `HNVSD` behind `head` (Formals B.8).
    pub fn encrypted(header: MessageHeader, head: HnvskV3) -> Self {
        Self { header, encryption: Some(head), body: Vec::new(), next_number: 2 }
    }

    /// Appends `segment` with the next segment number and, in a bank message,
    /// the number of the customer segment it refers to. Returns the number.
    ///
    /// Numbers stay below 998, which the envelope uses (Formals B.8); a
    /// segment that cannot be encoded leaves the message unchanged.
    pub fn push<S: Segment>(&mut self, segment: &S, reference: Option<u16>) -> Result<u16, EncodeError> {
        let number = self.next_number;
        if number >= ENCRYPTION_HEAD_NUMBER - 1 {
            return Err(EncodeError::Invalid { field: "segment number" });
        }
        let mut writer = Writer::new();
        codec::write(&mut writer, segment, number, reference)?;
        let bytes = writer.into_bytes();
        reserve_erasing(&mut self.body, bytes.len());
        self.body.extend_from_slice(&bytes);
        let mut bytes = bytes;
        bytes.zeroize();
        self.next_number = number.checked_add(1).ok_or(EncodeError::Invalid { field: "segment number" })?;
        Ok(number)
    }

    /// Appends segments that were encoded beforehand, for a security
    /// mechanism that wraps a body written by the engine. `segments` must be
    /// exactly `count` well-formed segments numbered consecutively from the
    /// builder's next number; anything else is refused and leaves the
    /// message unchanged.
    pub fn push_encoded(&mut self, segments: &[u8], count: u16) -> Result<(), EncodeError> {
        let refused = EncodeError::Invalid { field: "segments" };
        let next = self.next_number.checked_add(count).filter(|next| *next < ENCRYPTION_HEAD_NUMBER - 1);
        let next = next.ok_or(refused.clone())?;
        // The segments are the library's own output: bounded by their own
        // size, not by the limits for a bank's answers.
        let limits = Limits {
            max_message_len: segments.len(),
            max_segments: usize::from(count),
            max_elements: segments.len(),
            max_binary_len: segments.len(),
            ..Limits::default()
        };
        let mut deviations = Deviations::within(&limits);
        let parsed = wire::parse(segments, &limits, &mut deviations).map_err(|_| refused.clone())?;
        let numbered = parsed.segments().map(|segment| segment.head().number).eq(self.next_number..next);
        if !numbered || !deviations.is_empty() || !parsed.trailing().is_empty() {
            return Err(refused);
        }
        reserve_erasing(&mut self.body, segments.len());
        self.body.extend_from_slice(segments);
        self.next_number = next;
        Ok(())
    }

    /// Appends the encrypted content of `count` segments, numbered from the
    /// builder's next number, for a key mechanism that encrypts the body it
    /// sealed (HBCI B.5.4). Only into the envelope of a message built with
    /// [`MessageBuilder::encrypted`], and only once; anything else is
    /// refused and leaves the message unchanged. The tail gets the number
    /// after the encrypted segments (Formals B.8).
    pub fn push_encrypted(&mut self, ciphertext: &[u8], count: u16) -> Result<(), EncodeError> {
        let refused = EncodeError::Invalid { field: "encrypted data" };
        let next = self.next_number.checked_add(count).filter(|next| *next < ENCRYPTION_HEAD_NUMBER - 1);
        let next = next.ok_or(refused.clone())?;
        if self.encryption.is_none() || !self.body.is_empty() {
            return Err(refused);
        }
        reserve_erasing(&mut self.body, ciphertext.len());
        self.body.extend_from_slice(ciphertext);
        self.next_number = next;
        Ok(())
    }

    /// Writes head, envelope and tail and returns the message.
    pub fn finish(mut self) -> Result<Vec<u8>, EncodeError> {
        let mut rest = Writer::new();
        match &self.encryption {
            Some(head) => {
                codec::write(&mut rest, head, ENCRYPTION_HEAD_NUMBER, None)?;
                encrypted_data(&mut rest, &self.body)?;
            }
            None => rest.raw_segments(&self.body)?,
        }
        self.body.zeroize();
        let number = number(self.header.number)?;
        codec::write(&mut rest, &HnhbsV1 { number }, self.next_number, None)?;
        let head = |size: u64| -> Result<Vec<u8>, EncodeError> {
            let size = MessageSize::new(size).map_err(|_| EncodeError::Invalid { field: "size" })?;
            let protocol =
                Num::new(u64::from(self.header.protocol)).map_err(|_| EncodeError::Invalid { field: "protocol" })?;
            let head = HnhbkV3 {
                size,
                protocol,
                dialog_id: self.header.dialog_id.clone(),
                number,
                reference: self.header.reference.clone(),
            };
            codec::to_bytes(&head, 1, None)
        };
        // The size has a fixed width of twelve digits, so the head's length
        // does not depend on its value.
        let len = head(0)?.len().saturating_add(rest.len());
        let mut message = head(u64::try_from(len).unwrap_or(u64::MAX))?;
        let rest = rest.into_bytes();
        reserve_erasing(&mut message, rest.len());
        message.extend_from_slice(&rest);
        let mut rest = rest;
        rest.zeroize();
        Ok(message)
    }
}

/// `HNVSD:999:1+@len@<segments>'` (HBCI B.5.4), written from the collected
/// segments without another copy of them.
fn encrypted_data(writer: &mut Writer, segments: &[u8]) -> Result<(), EncodeError> {
    let head =
        SegmentHead { id: HnvsdV1::ID, number: ENCRYPTED_DATA_NUMBER, version: HnvsdV1::VERSION, reference: None };
    writer.begin_segment(&head)?;
    writer.next_element()?;
    writer.binary(segments)?;
    writer.end_segment()?;
    Ok(())
}

/// The message number as `num ..4` (Formals B.5.2).
fn number(value: u16) -> Result<Num<4>, EncodeError> {
    Num::new(u64::from(value)).map_err(|_| EncodeError::Invalid { field: "number" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::Conformance;
    use crate::types::DialogId;
    use crate::v3::segment::DecodeCx;

    fn header() -> MessageHeader {
        MessageHeader { protocol: 300, dialog_id: DialogId::new("0").unwrap(), number: 1, reference: None }
    }

    fn encryption_head() -> HnvskV3 {
        let bytes = b"HNVSK:998:3+RAH:10+4+1+1::0+1:20261204:120000+2:2:14:@8@ABCDEFGH:6:1+280:12345678:bank:V:1:1+0'";
        let mut deviations = Deviations::new();
        codec::from_bytes::<HnvskV3>(bytes, &mut DecodeCx::new(Conformance::Strict, &mut deviations)).unwrap().segment
    }

    #[test]
    fn encrypted_content_goes_into_an_envelope_once() {
        // [HBCI B.5.4] the encrypted data of a key mechanism are the one value
        // of HNVSD; the tail is numbered after the segments they hold
        // [Formals B.8].
        let mut plain = MessageBuilder::new(header());
        assert!(plain.push_encrypted(&[1, 2], 1).is_err(), "no envelope");
        let mut sealed = MessageBuilder::encrypted(header(), encryption_head());
        sealed.push_encrypted(&[1, 2, 3], 3).unwrap();
        assert!(sealed.push_encrypted(&[4], 1).is_err(), "only once");
        let message = sealed.finish().unwrap();
        assert!(message.ends_with(b"HNVSD:999:1+@3@\x01\x02\x03'HNHBS:5:1+1'"), "{message:?}");
    }
}
