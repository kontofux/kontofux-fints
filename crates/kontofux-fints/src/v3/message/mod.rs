//! Messages: the frame of head and tail around the segments (Formals B.5 to
//! B.8).
//!
//! - Every message starts with `HNHBK` (segment 1) and ends with `HNHBS`; the
//!   size in the head is the size of the whole message in bytes, twelve
//!   digits with leading zeros (B.5.2, G "Nachrichtengröße").
//! - Segments are numbered from 1 without gaps. In an encrypted message
//!   `HNVSK` has number 998 and `HNVSD` 999; the segments inside `HNVSD`
//!   keep their numbers, so the tail has the number it would have without
//!   encryption (B.8).
//! - The tail repeats the message number of the head (B.5.3). Customer
//!   messages carry no reference to another message, bank messages always
//!   (B.5.2).
//! - A message must start with `HNHBK:1:` (B.7.5.2).
//!
//! [`MessageBuilder`] writes customer and bank messages (the latter for the
//! test kit's mock bank); [`read`] takes the frame of a message apart
//! ([`Frame`]) without opening the encryption envelope. What the envelope
//! contains is decided by the security mechanism ([`crate::security`]),
//! which opens it; with PIN/TAN it is the signed segments in clear text.
//! [`Frame::contents`] then reads the segments.

mod build;
mod read;
mod render;

use std::fmt;

use crate::types::DialogId;
use crate::v3::segment::SegmentError;
use crate::v3::segment::admin::MessageReference;
use crate::v3::wire::WireError;

pub use self::build::MessageBuilder;
pub use self::read::{Frame, Incoming, read, read_with};
pub use self::render::render;

/// The number of the encryption head (Formals B.8).
pub const ENCRYPTION_HEAD_NUMBER: u16 = 998;
/// The number of the encrypted data (Formals B.8).
pub const ENCRYPTED_DATA_NUMBER: u16 = 999;

/// What the head of a message says, except its size, which the builder
/// computes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageHeader {
    /// HBCI-Version: `300` for FinTS 3.0.
    pub protocol: u16,
    /// Dialog-ID: `0` in the first customer message of a dialog.
    pub dialog_id: DialogId,
    /// Nachrichtennummer, from 1.
    pub number: u16,
    /// Bezugsnachricht: `None` for customer messages, the answered customer
    /// message for bank messages.
    pub reference: Option<MessageReference>,
}

/// Why bytes are not a message.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MessageError {
    /// The bytes violate the syntax.
    Wire(WireError),
    /// A structural segment (head, tail, envelope) could not be decoded, or
    /// a deviation was refused in `Strict` mode.
    Segment(SegmentError),
    /// The message does not start with `HNHBK:1:` (Formals B.7.5.2).
    NoHead,
    /// The last segment is not `HNHBS` (Formals B.5.3).
    NoTail,
    /// Head and tail carry different message numbers (Formals B.5.3).
    NumberMismatch {
        /// The number in the head.
        head: u16,
        /// The number in the tail.
        tail: u16,
    },
    /// `HNVSK` without `HNVSD` right after it, or the other way round, or
    /// segments outside the envelope (Formals B.8).
    BrokenEnvelope,
}

impl fmt::Display for MessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wire(error) => error.fmt(f),
            Self::Segment(error) => error.fmt(f),
            Self::NoHead => f.write_str("the message does not start with its head"),
            Self::NoTail => f.write_str("the message does not end with its tail"),
            Self::NumberMismatch { head, tail } => {
                write!(f, "the head says message {head}, the tail message {tail}")
            }
            Self::BrokenEnvelope => f.write_str("the encryption envelope is incomplete"),
        }
    }
}

impl std::error::Error for MessageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Wire(error) => Some(error),
            Self::Segment(error) => Some(error),
            _ => None,
        }
    }
}

impl From<WireError> for MessageError {
    fn from(error: WireError) -> Self {
        Self::Wire(error)
    }
}

impl From<SegmentError> for MessageError {
    fn from(error: SegmentError) -> Self {
        Self::Segment(error)
    }
}
