//! Reading messages (Formals B.5, B.7.5.2, B.8).

use std::ops::Range;

use super::{ENCRYPTED_DATA_NUMBER, ENCRYPTION_HEAD_NUMBER, MessageError};
use crate::compat::{Conformance, Deviation, DeviationKind, Deviations, Location};
use crate::feedback::{Feedback, FeedbackSet, ReturnCode, Scope};
use crate::limits::Limits;
use crate::v3::segment::admin::{HirmgV2, HirmsV2, HnhbkV3, HnhbsV1};
use crate::v3::segment::element::Element;
use crate::v3::segment::security::{HnvsdV1, HnvskV3};
use crate::v3::segment::{DecodeCx, Segment, SegmentError};
use crate::v3::wire::{self, RawMessage, RawSegment, RawValue, WireError};

/// A message as it arrived: its decoded head, and the frame of head, tail
/// and what lies between them, the security envelope (`HNVSK`, `HNVSD`)
/// **not opened** (Formals B.5, B.8).
///
/// What the envelope holds is the security mechanism's business
/// ([`crate::security::Mechanism::open`]): with PIN/TAN the signed segments
/// in clear text, with a key the encrypted ones. [`Frame::contents`] then
/// takes the segments apart, from the opened envelope or, for a message the
/// bank sent without one (Formals B.7.6), from between head and tail.
#[derive(Debug)]
pub struct Frame<'a> {
    header: HnhbkV3,
    outer: RawMessage<'a>,
    encrypted: bool,
}

impl<'a> Frame<'a> {
    /// The decoded head.
    pub fn header(&self) -> &HnhbkV3 {
        &self.header
    }

    /// The message as it arrived, envelope included.
    pub fn outer(&self) -> &RawMessage<'a> {
        &self.outer
    }

    /// Whether the segments are inside `HNVSK`/`HNVSD`: segment 2 is the
    /// encryption head, segment 3 the encrypted data (Formals B.8).
    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    /// The segments of the message: `opened`, the content of the envelope
    /// as the security mechanism opened it, or the segments between head
    /// and tail of a message without envelope (`opened` is then `None`).
    ///
    /// `opened` is untrusted input like the message. Fails with
    /// [`MessageError::BrokenEnvelope`] if `opened` is given for a message
    /// without envelope or missing for one with it; gaps in the numbering
    /// are deviations ([`DeviationKind::SegmentNumberGap`]).
    pub fn contents<'c>(
        &'c self,
        opened: Option<&'c [u8]>,
        limits: &Limits,
        conformance: Conformance,
        deviations: &mut Deviations,
    ) -> Result<Incoming<'c>, MessageError> {
        let cx = &mut DecodeCx::new(conformance, deviations).within(limits);
        let count = self.outer.len();
        let (middle, inner) = match (self.encrypted, opened) {
            (true, Some(content)) => (1..1, Some(parse(content, limits, cx)?)),
            (false, None) => (1..count.saturating_sub(1), None),
            _ => return Err(MessageError::BrokenEnvelope),
        };
        let incoming = Incoming { header: &self.header, outer: &self.outer, middle, inner };
        numbering(&incoming, cx)?;
        Ok(incoming)
    }
}

/// The segments of a message between head and tail in message order, the
/// envelope replaced by its opened content ([`Frame::contents`]).
#[derive(Debug)]
pub struct Incoming<'c> {
    header: &'c HnhbkV3,
    outer: &'c RawMessage<'c>,
    /// The positions in `outer` of the segments between head and tail;
    /// empty when they arrived inside the envelope.
    middle: Range<usize>,
    inner: Option<RawMessage<'c>>,
}

impl<'c> Incoming<'c> {
    /// The decoded head of the message.
    pub fn header(&self) -> &HnhbkV3 {
        self.header
    }

    /// The segments between head and tail in message order, the envelope
    /// replaced by its content.
    pub fn segments(&self) -> impl Iterator<Item = RawSegment<'_, 'c>> {
        let middle = self.middle.clone();
        self.outer
            .segments()
            .skip(middle.start)
            .take(middle.len())
            .chain(self.inner.iter().flat_map(RawMessage::segments))
    }

    /// Every return code of the message in wire order: those of `HIRMG` with
    /// [`Scope::Message`], those of each `HIRMS` with the scope of the
    /// segment its head refers to (Formals B.7.2, B.7.3). A `HIRMS` without a
    /// reference is read as about the whole message and reported as
    /// [`DeviationKind::MissingReferenceSegment`].
    ///
    /// The codes are what the engine acts on: in `Tolerant` mode a return
    /// code segment that does not decode still gives every code it holds,
    /// without text and parameters, and is reported as
    /// [`DeviationKind::UndecodableSegment`].
    pub fn feedback(&self, cx: &mut DecodeCx<'_>) -> Result<FeedbackSet, SegmentError> {
        let mut set = FeedbackSet::new();
        for segment in self.segments() {
            let head = segment.head();
            let scope = if head.id == HirmgV2::ID {
                Scope::Message
            } else if head.id == HirmsV2::ID {
                hirms_scope(&segment, cx)?
            } else {
                continue;
            };
            let mark = cx.mark();
            let entries = match head.id == HirmgV2::ID {
                true => HirmgV2::decode(&segment, cx).map(|hirmg| hirmg.feedback),
                false => HirmsV2::decode(&segment, cx).map(|hirms| hirms.feedback),
            };
            match entries {
                Ok(entries) => entries.iter().for_each(|entry| set.push(entry.to_feedback(scope))),
                Err(error) => {
                    cx.forget_since(mark);
                    codes_only(&segment, scope, cx, error)?.into_iter().for_each(|feedback| set.push(feedback));
                }
            }
        }
        Ok(set)
    }
}

/// The scope of a `HIRMS`: the segment its head refers to, or the whole
/// message for one without reference (a deviation).
fn hirms_scope(segment: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Scope, SegmentError> {
    let head = segment.head();
    match head.reference {
        Some(number) => Ok(Scope::Segment { number }),
        None => {
            let location = Location::segment(head.id, head.number);
            cx.deviation(Deviation::new(DeviationKind::MissingReferenceSegment, location))?;
            Ok(Scope::Message)
        }
    }
}

/// The return codes of a return code segment that does not decode as a
/// whole: the first group element of each data element that is a code.
/// Fails with `error` in `Strict` mode and for a hit limit.
fn codes_only(
    segment: &RawSegment<'_, '_>,
    scope: Scope,
    cx: &mut DecodeCx<'_>,
    error: SegmentError,
) -> Result<Vec<Feedback>, SegmentError> {
    if cx.conformance() == Conformance::Strict || matches!(error, SegmentError::Wire(WireError::Limit(_))) {
        return Err(error);
    }
    let head = segment.head();
    cx.deviation(Deviation::new(DeviationKind::UndecodableSegment, Location::segment(head.id, head.number)))?;
    let codes = (2..=segment.element_count())
        .filter_map(|element| segment.ge(element, 1))
        .filter_map(|value| ReturnCode::decode(value).ok())
        .map(|code| Feedback::new(code, scope, ""))
        .collect();
    Ok(codes)
}

/// Reads the frame of one message in [`Conformance::Tolerant`] mode.
///
/// `input` is untrusted. Accepted deviations are appended to `deviations`:
/// those of the syntax ([`wire::parse`]) and a size in the head that differs
/// from the actual size
/// ([`MessageSizeMismatch`](DeviationKind::MessageSizeMismatch)). The
/// segments come out of [`Frame::contents`].
pub fn read<'a>(input: &'a [u8], limits: &Limits, deviations: &mut Deviations) -> Result<Frame<'a>, MessageError> {
    read_with(input, limits, Conformance::Tolerant, deviations)
}

/// Reads the frame of one message; in [`Conformance::Strict`] mode every
/// deviation is an error ([`MessageError::Segment`] with
/// [`SegmentError::Deviation`]).
pub fn read_with<'a>(
    input: &'a [u8],
    limits: &Limits,
    conformance: Conformance,
    deviations: &mut Deviations,
) -> Result<Frame<'a>, MessageError> {
    let cx = &mut DecodeCx::new(conformance, deviations).within(limits);
    let outer = parse(input, limits, cx)?;
    let header = head(&outer, cx)?;
    let count = outer.len();
    let tail = count.checked_sub(1).and_then(|last| outer.segment(last));
    let tail = tail.filter(|segment| count >= 2 && segment.head().id == HnhbsV1::ID);
    let tail = HnhbsV1::decode(&tail.ok_or(MessageError::NoTail)?, cx)?;
    if tail.number != header.number {
        let (head, tail) = (header.number.get(), tail.number.get());
        return Err(MessageError::NumberMismatch {
            head: u16::try_from(head).unwrap_or(u16::MAX),
            tail: u16::try_from(tail).unwrap_or(u16::MAX),
        });
    }
    let encrypted = envelope(&outer)?;
    if encrypted {
        let pairs = outer.segments().skip(1).take(2).zip([ENCRYPTION_HEAD_NUMBER, ENCRYPTED_DATA_NUMBER]);
        for (segment, number) in pairs {
            check_number(&segment, number, cx)?;
        }
    }
    // The trailing bytes are a part of the input.
    let actual = input.len().saturating_sub(outer.trailing().len());
    if u64::try_from(actual).ok() != Some(header.size.get()) {
        let location = Location { segment: Some(HnhbkV3::ID), number: Some(1), element: None };
        cx.deviation(Deviation::new(DeviationKind::MessageSizeMismatch, location))?;
    }
    Ok(Frame { header, outer, encrypted })
}

/// Parses bytes as segments; their deviations go through `cx`.
fn parse<'a>(input: &'a [u8], limits: &Limits, cx: &mut DecodeCx<'_>) -> Result<RawMessage<'a>, MessageError> {
    let mut found = Deviations::within(limits);
    let message = wire::parse(input, limits, &mut found)?;
    for deviation in found.into_vec() {
        cx.deviation(deviation)?;
    }
    Ok(message)
}

/// The head: `HNHBK` as segment 1 (Formals B.7.5.2).
fn head(outer: &RawMessage<'_>, cx: &mut DecodeCx<'_>) -> Result<HnhbkV3, MessageError> {
    let first = outer.segment(0).filter(|segment| segment.head().id == HnhbkV3::ID && segment.head().number == 1);
    Ok(HnhbkV3::decode(&first.ok_or(MessageError::NoHead)?, cx)?)
}

/// Whether the message has the envelope: either no `HNVSK`/`HNVSD` at all,
/// or exactly head, `HNVSK`, `HNVSD` with its data, tail (Formals B.8).
fn envelope(outer: &RawMessage<'_>) -> Result<bool, MessageError> {
    let is_envelope = |segment: RawSegment<'_, '_>| [HnvskV3::ID, HnvsdV1::ID].contains(&segment.head().id);
    if !outer.segments().any(is_envelope) {
        return Ok(false);
    }
    let ids: Vec<_> = outer.segments().map(|segment| segment.head().id).collect();
    if outer.len() != 4 || ids.get(1) != Some(&HnvskV3::ID) || ids.get(2) != Some(&HnvsdV1::ID) {
        return Err(MessageError::BrokenEnvelope);
    }
    let data = outer.segment(2).filter(|segment| segment.element_count() == 2);
    match data.is_some_and(|segment| matches!(segment.de(2), Some(RawValue::Binary(_)))) {
        true => Ok(true),
        false => Err(MessageError::BrokenEnvelope),
    }
}

/// Checks that the segments between head and tail and the tail are
/// numbered 2, 3, … in message order, the content of the envelope included
/// (Formals B.5.1, B.8); each gap is a deviation.
fn numbering(incoming: &Incoming<'_>, cx: &mut DecodeCx<'_>) -> Result<(), SegmentError> {
    let mut expected = 2u16;
    let tail = incoming.outer.len().checked_sub(1).and_then(|last| incoming.outer.segment(last));
    for segment in incoming.segments().chain(tail) {
        check_number(&segment, expected, cx)?;
        expected = segment.head().number.saturating_add(1);
    }
    Ok(())
}

fn check_number(segment: &RawSegment<'_, '_>, expected: u16, cx: &mut DecodeCx<'_>) -> Result<(), SegmentError> {
    let head = segment.head();
    if head.number != expected {
        cx.deviation(Deviation::new(DeviationKind::SegmentNumberGap, Location::segment(head.id, head.number)))?;
    }
    Ok(())
}
