//! Layer (b): typed, versioned segments and their negotiation.
//!
//! A segment version is immutable in the standard, so it maps to an immutable
//! Rust type: one struct per (segment identifier, version), field by field as
//! in the specification table (docs/ARCHITECTURE.md §5). `HktanV7` is HKTAN
//! version 7.
//!
//! - [`Segment`] is the codec contract. It is implemented in *both*
//!   directions for every segment: a client only needs to encode requests and
//!   decode responses, but the symmetric codec is what makes an in-process
//!   mock bank, redaction and round-trip property tests possible.
//! - [`segment!`](crate::segment) defines regular segments as a table.
//!   Irregular ones implement [`Segment`] by hand.
//! - [`Family`] names the implemented versions of one segment identifier, and
//!   [`Catalog`] negotiates the version to use from what the bank offers.
//! - [`element`] holds the data element formats of Formals B.4 (`an`, `num`,
//!   `dat`, …) and [`group`] the data element groups shared by many segments
//!   (`kik`, `ktv`, `kti`, `btg`).
//! - [`field`] is the walk that reads and writes the fields of a segment
//!   position by position; the macros generate it, hand-written codecs use
//!   it directly.
//! - [`codec`] turns one segment into bytes and back, for tools and tests.
//!
//! # Module layout
//!
//! One module per group of segments, one struct per segment version:
//!
//! | Module | Segments | Source |
//! |---|---|---|
//! | [`admin`] | HNHBK, HNHBS, HIRMG, HIRMS, HKIDN, HKVVB, HIKIM, HKSYN, HISYN, HKEND | Formals B.5, B.7, C.3, C.4, C.8 |
//! | [`parameters`] | HIBPA, HIKOM, HISHV, HIUPA, HIUPD | Formals D, E, I.5 |
//! | [`security`] | HNSHK, HNSHA, HNVSK, HNVSD | HBCI B.5, PINTAN B.9 |
//! | [`pintan`] | HIPINS, HITANS, HKTAN, HITAN, HKTAB, HITAB, HITABS | PINTAN B.5, B.8, C.3.1 |
//! | [`business`] | the business transactions of Messages and VOP, one module each | Messages C, VOP C.10.7 |
//!
//! A new business transaction is a new module under [`business`], a new
//! segment version a new struct (docs/ARCHITECTURE.md §13): an addition,
//! never a change.
//!
//! [`Segment`] is deliberately not sealed: segments specific to a banking
//! association or a bank can be defined outside this crate and sent through
//! [`crate::op::Custom`].

#[macro_use]
mod code;

#[cfg(test)]
pub(crate) mod canary;
mod catalog;
mod error;
pub(crate) mod macros;

pub mod admin;
pub mod business;
pub mod codec;
pub mod element;
pub mod field;
pub mod group;
pub mod parameters;
pub mod pintan;
pub mod registry;
pub mod security;

use crate::compat::{Conformance, Deviation, Deviations};
use crate::limits::Limits;
use crate::types::SegmentId;
use crate::v3::wire::RawSegment;

pub use self::admin::{
    FeedbackEntry, HikimV2, HirmgV2, HirmsV2, HisynV4, HkendV1, HkidnV2, HksynV3, HkvvbV3, HnhbkV3, HnhbsV1,
};
pub use self::catalog::Catalog;
pub use self::code::CodeValue;
pub use self::error::{EncodeError, SegmentError};
pub use self::field::SegmentWriter;
pub use self::parameters::{HibpaV3, HikomV4, HishvV3, HiupaV4, HiupdV6};
pub use self::pintan::{
    HipinsV1, HitabV4, HitabV5, HitabsV4, HitabsV5, Hitan, HitanV6, HitanV7, Hitans, HitansV6, HitansV7, Hktab,
    HktabV4, HktabV5, Hktan, HktanV6, HktanV7,
};
pub use self::security::{HnshaV2, HnshkV4, HnvsdV1, HnvskV3};

/// What a segment is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Role {
    /// Sent by the customer: a business transaction or administrative request.
    Request,
    /// Sent by the bank in answer to a request segment.
    Response,
    /// Part of the bank parameter data: describes what a bank offers for one
    /// transaction (`HIxxxS`).
    Parameter,
    /// Message structure and security: heads, tails, return codes.
    Admin,
}

/// The codec of one segment version.
///
/// # Contract
///
/// - `decode` reads untrusted input: it must not panic, must report every
///   accepted deviation through the context and must fail rather than guess.
/// - `encode` is strict: a value that cannot be represented exactly (too
///   long, outside the character set, a missing mandatory field) is an
///   [`EncodeError`], never truncated or replaced.
/// - `decode(encode(x))` yields `x`.
pub trait Segment: Sized {
    /// The segment identifier, for example `HKSAL`.
    const ID: SegmentId;
    /// The segment version this type implements.
    const VERSION: u16;
    /// What the segment is for.
    const ROLE: Role;

    /// Decodes the segment from its raw form.
    fn decode(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError>;

    /// Writes the data elements of the segment after its head.
    fn encode(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError>;
}

/// All implemented versions of one segment identifier.
///
/// Implemented by the `#[non_exhaustive]` enum that has one variant per
/// version (for example `Hksal { V6, V7, V8 }`). Adding a version adds a
/// variant and an entry here; nothing else in the public API changes.
pub trait Family {
    /// The segment identifier.
    const ID: SegmentId;
    /// The versions this crate implements, in ascending order.
    const IMPLEMENTED: &'static [u16];
}

/// The context of one decode: the conformance mode, the bounds for
/// segments read from bytes ([`codec::from_bytes`]) and the place where
/// accepted deviations are reported.
#[derive(Debug)]
pub struct DecodeCx<'a> {
    conformance: Conformance,
    deviations: &'a mut Deviations,
    limits: Limits,
    /// Whether what is read must also keep the rules of writing.
    writable: bool,
}

impl<'a> DecodeCx<'a> {
    /// A context that reports into `deviations`, with [`Limits::default`].
    pub fn new(conformance: Conformance, deviations: &'a mut Deviations) -> Self {
        Self { conformance, deviations, limits: Limits::default(), writable: false }
    }

    /// The same context for data that must be writable again: a rule its
    /// table enforces only when writing (a bank's data is otherwise read as
    /// it comes) is an error here as well. For the round trip of
    /// [`registry::round_trip`].
    #[must_use]
    pub(crate) fn writable(mut self) -> Self {
        self.writable = true;
        self
    }

    /// Whether the rules of writing hold for what is read
    /// ([`DecodeCx::writable`]).
    pub(crate) fn is_writable(&self) -> bool {
        self.writable
    }

    /// The same context with the bounds `limits`.
    #[must_use]
    pub fn within(mut self, limits: &Limits) -> Self {
        self.limits = limits.clone();
        self
    }

    /// The bounds in effect.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The conformance mode in effect.
    pub fn conformance(&self) -> Conformance {
        self.conformance
    }

    /// How many deviations are recorded so far, to give an attempt up with
    /// [`DecodeCx::forget_since`].
    pub(crate) fn mark(&self) -> usize {
        self.deviations.len()
    }

    /// Forgets the deviations recorded since `mark`.
    pub(crate) fn forget_since(&mut self, mark: usize) {
        self.deviations.truncate(mark);
    }

    /// The deviations recorded since `mark`.
    pub(crate) fn since(&self, mark: usize) -> &[Deviation] {
        self.deviations.as_slice().get(mark..).unwrap_or_default()
    }

    /// Reports a deviation. In [`Conformance::Tolerant`] mode it is recorded
    /// and decoding goes on; in [`Conformance::Strict`] mode it is returned
    /// as an error.
    pub fn deviation(&mut self, deviation: Deviation) -> Result<(), SegmentError> {
        match self.conformance {
            Conformance::Strict => Err(SegmentError::Deviation(deviation)),
            Conformance::Tolerant => self.deviations.push(deviation).map_err(|limit| SegmentError::Wire(limit.into())),
        }
    }
}
