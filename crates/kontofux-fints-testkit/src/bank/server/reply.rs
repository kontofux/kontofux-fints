//! The bank's answer as it is put together: return codes for the message
//! and per customer segment (Formals B.7.2, B.7.3), then the data segments,
//! written with the library's own message builder.

use std::fmt;

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::{DialogId, ElementRef, SegmentId};
use kontofux_fints::v3::message::{MessageBuilder, MessageHeader};
use kontofux_fints::v3::segment::admin::MessageReference;
use kontofux_fints::v3::segment::element::{An, Num};
use kontofux_fints::v3::segment::security::HnvskV3;
use kontofux_fints::v3::segment::{EncodeError, FeedbackEntry, HirmgV2, HirmsV2, Segment, codec};

use crate::bank::rah::envelope::Seal;

/// Writes a segment at a number with a reference.
type Write = Box<dyn FnOnce(u16, Option<u16>) -> Result<Vec<u8>, EncodeError> + Send>;

/// A segment of the answer, written once its number is known. Its id and
/// reference stay visible, so that a scenario can reshape the answer
/// ([`crate::bank::Reshape`]).
pub(crate) struct Deferred {
    id: SegmentId,
    reference: Option<u16>,
    write: Write,
}

/// A segment of the bank, written at `number` with its reference to the
/// customer segment it answers.
pub(crate) fn deferred<S: Segment + Send + 'static>(segment: S, reference: Option<u16>) -> Deferred {
    Deferred {
        id: S::ID,
        reference,
        write: Box::new(move |number, reference| codec::to_bytes(&segment, number, reference)),
    }
}

impl Deferred {
    fn write(self, number: u16) -> Result<Vec<u8>, EncodeError> {
        (self.write)(number, self.reference)
    }
}

/// One return code as the bank writes it: code, text, parameters and,
/// for a code about one element, its position.
#[derive(Debug, Clone)]
pub(crate) struct Code {
    pub(crate) code: u16,
    pub(crate) text: String,
    pub(crate) parameters: Vec<String>,
    pub(crate) element: Option<ElementRef>,
}

impl Code {
    pub(crate) fn new(code: u16, text: &str) -> Self {
        Self { code, text: text.to_owned(), parameters: Vec::new(), element: None }
    }

    #[must_use]
    pub(crate) fn parameters(mut self, parameters: impl IntoIterator<Item = String>) -> Self {
        self.parameters = parameters.into_iter().collect();
        self
    }

    #[must_use]
    pub(crate) fn element(mut self, element: ElementRef) -> Self {
        self.element = Some(element);
        self
    }

    fn entry(&self) -> Result<FeedbackEntry, EncodeError> {
        let invalid = |_| EncodeError::Invalid { field: "feedback" };
        Ok(FeedbackEntry {
            code: ReturnCode::new(self.code).map_err(invalid)?,
            element: self.element,
            text: Some(An::new(&self.text).map_err(invalid)?),
            parameters: self
                .parameters
                .iter()
                .map(|parameter| An::new(parameter).map_err(invalid))
                .collect::<Result<_, _>>()?,
        })
    }
}

fn entries(codes: &[Code]) -> Result<Vec<FeedbackEntry>, EncodeError> {
    codes.iter().map(Code::entry).collect()
}

/// The answer to one customer message.
#[derive(Default)]
pub(crate) struct Answer {
    message: Vec<Code>,
    segments: Vec<(u16, Vec<Code>)>,
    data: Vec<Deferred>,
    /// Byte edits of the written segments: id, bytes to find, replacement.
    patches: Vec<(SegmentId, Vec<u8>, Vec<u8>)>,
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer").field("data", &self.data.len()).finish_non_exhaustive()
    }
}

impl Answer {
    /// A return code for the whole message (`HIRMG`).
    pub(crate) fn message(&mut self, code: u16, text: &str) -> &mut Self {
        self.message.push(Code::new(code, text));
        self
    }

    /// A return code for the customer segment `number` (`HIRMS`).
    pub(crate) fn segment(&mut self, number: u16, code: u16, text: &str) -> &mut Self {
        self.segment_code(number, Code::new(code, text))
    }

    /// A return code with everything the bank sends along.
    pub(crate) fn segment_code(&mut self, number: u16, code: Code) -> &mut Self {
        match self.segments.iter_mut().find(|(reference, _)| *reference == number) {
            Some((_, codes)) => codes.push(code),
            None => self.segments.push((number, vec![code])),
        }
        self
    }

    /// Replaces every return code by `code` for the whole message.
    pub(crate) fn only_message_code(&mut self, code: Code) -> &mut Self {
        self.message = vec![code];
        self.segments.clear();
        self
    }

    /// The return codes for the whole message, to change.
    pub(crate) fn message_codes(&mut self) -> &mut Vec<Code> {
        &mut self.message
    }

    /// The return codes per customer segment, to change.
    pub(crate) fn segment_codes(&mut self) -> &mut Vec<(u16, Vec<Code>)> {
        &mut self.segments
    }

    /// Leaves out the data segments with `id`.
    pub(crate) fn omit(&mut self, id: SegmentId) {
        self.data.retain(|segment| segment.id != id);
    }

    /// Writes the data segments with `id` without their reference to a
    /// customer segment ("Bezugssegment").
    pub(crate) fn unreference(&mut self, id: SegmentId) {
        self.refer(id, None);
    }

    /// Writes the data segments with `id` with `reference` instead of
    /// their own.
    pub(crate) fn refer(&mut self, id: SegmentId, reference: Option<u16>) {
        self.data.iter_mut().filter(|segment| segment.id == id).for_each(|segment| segment.reference = reference);
    }

    /// Replaces the first occurrence of `find` in each written segment with
    /// `id` by `replace`, byte for byte: for answers the library's strict
    /// writer cannot produce (a control byte in a text).
    pub(crate) fn patch(&mut self, id: SegmentId, find: Vec<u8>, replace: Vec<u8>) {
        self.patches.push((id, find, replace));
    }

    /// A data segment.
    pub(crate) fn data(&mut self, segment: Deferred) -> &mut Self {
        self.data.push(segment);
        self
    }

    /// Data segments, in order.
    pub(crate) fn extend(&mut self, segments: impl IntoIterator<Item = Deferred>) -> &mut Self {
        self.data.extend(segments);
        self
    }

    /// Writes the answer: head, `HIRMG`, the `HIRMS`, the data, tail; in
    /// the envelope of the request if it had one, or sealed with RAH-10
    /// (signed and encrypted, or signed in clear text) as the frame says.
    pub(crate) fn finish(mut self, frame: &Frame) -> Result<Vec<u8>, EncodeError> {
        if self.message.is_empty() {
            self.message.push(Code::new(10, "Nachricht entgegengenommen."));
        }
        let mut segments: Vec<Deferred> = vec![deferred(HirmgV2 { feedback: entries(&self.message)? }, None)];
        for (reference, codes) in self.segments {
            segments.push(deferred(HirmsV2 { feedback: entries(&codes)? }, Some(reference)));
        }
        segments.extend(self.data);
        let first: u16 = if frame.seal.as_ref().is_some_and(Seal::signs) { 3 } else { 2 };
        let mut body = Vec::new();
        let mut number = first;
        for segment in segments {
            let id = segment.id;
            let mut bytes = segment.write(number)?;
            for (_, find, replace) in self.patches.iter().filter(|(patched, _, _)| *patched == id) {
                bytes = patched(bytes, find, replace);
            }
            body.extend(bytes);
            number = number.saturating_add(1);
        }
        let count = number.saturating_sub(first);
        let header = MessageHeader {
            protocol: 300,
            dialog_id: frame.dialog.clone(),
            number: frame.number,
            reference: Some(MessageReference {
                dialog_id: frame.dialog.clone(),
                number: Num::new(u64::from(frame.number)).map_err(|_| EncodeError::Invalid { field: "number" })?,
            }),
        };
        if let Some(seal) = &frame.seal {
            return seal.message(header, &body, count);
        }
        let mut message = match &frame.encryption {
            Some(head) => MessageBuilder::encrypted(header, head.clone()),
            None => MessageBuilder::new(header),
        };
        message.push_encoded(&body, count)?;
        message.finish()
    }
}

/// `bytes` with the first occurrence of `find` replaced by `replace`.
fn patched(bytes: Vec<u8>, find: &[u8], replace: &[u8]) -> Vec<u8> {
    let found = (!find.is_empty()).then(|| bytes.windows(find.len()).position(|window| window == find)).flatten();
    let Some(start) = found else { return bytes };
    let (before, after) = bytes.split_at(start);
    let mut result = before.to_vec();
    result.extend_from_slice(replace);
    result.extend_from_slice(after.get(find.len()..).unwrap_or_default());
    result
}

/// How the answer is framed: dialog, number and envelope.
#[derive(Debug, Clone)]
pub(crate) struct Frame {
    pub(crate) dialog: DialogId,
    pub(crate) number: u16,
    /// The PIN/TAN envelope of the request, given back.
    pub(crate) encryption: Option<HnvskV3>,
    /// How a RAH-10 answer is sealed, decided where it is answered; the
    /// keys are added before it is written ([`Frame::seal`]).
    pub(crate) rah: Option<RahMode>,
    /// The RAH-10 seal with its keys.
    pub(crate) seal: Option<Seal>,
}

/// How the bank seals a RAH-10 answer (Formals C.1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RahMode {
    /// Signed, if the bank signs, and encrypted for the user.
    Encrypted,
    /// Signed, if the bank signs, in clear text: the answers to the first
    /// key request and to a lock, and to what the bank could not decrypt.
    Clear,
}
