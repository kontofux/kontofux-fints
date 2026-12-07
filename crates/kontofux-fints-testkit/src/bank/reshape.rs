//! General knobs for the shape of the mock bank's answers: return codes on
//! other segments than the standard names, other message codes, data
//! segments left out or without their reference. Real banks answer in such
//! shapes (the core's docs/GUIDE.md, "Bank specifics"); a scenario
//! reproduces them with [`Scenario::reshape`](super::Scenario::reshape)
//! instead of one-off switches.
//!
//! The edits apply to the answer the bank wrote, after it processed the
//! message as usual: what the bank executed stays executed.

use kontofux_fints::feedback::ReturnCode;
use kontofux_fints::types::SegmentId;

use super::server::reply::{Answer, Code};
use super::server::request::Request;

/// What a return code refers to [Formals B.7.2, B.7.3].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Target {
    /// The whole message (`HIRMG`).
    Message,
    /// The customer segment with this id in the message (`HIRMS` with its
    /// number), for example `HKIDN`, `HKTAN`, `HKVPP` or the order segment.
    /// An id the message does not carry leaves the edit without effect.
    Segment(SegmentId),
}

/// One change to the bank's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reshape {
    /// Adds `code` for `to`, with the return parameters `parameters`.
    Add {
        /// What the code refers to.
        to: Target,
        /// The code.
        code: ReturnCode,
        /// "Rückmeldungsparameter", for example the new user id of 3072.
        parameters: Vec<String>,
    },
    /// Moves every occurrence of a code to `to`, keeping text and
    /// parameters.
    Move(ReturnCode, Target),
    /// Removes every occurrence of a code.
    Remove(ReturnCode),
    /// Removes every code of the target.
    Clear(Target),
    /// Replaces the codes of the whole message by this one, for example
    /// 3060 "Teilweise liegen Warnungen vor" or 9050 "Teilweise fehlerhaft"
    /// instead of 0010 [Codes B.3, B.4].
    MessageCode(ReturnCode),
    /// Leaves out the bank's data segments with this id (`HITAN`, `HIVPP`,
    /// a result segment).
    Omit(SegmentId),
    /// Writes the bank's data segments with this id without their
    /// reference to a customer segment ("Bezugssegment").
    Unreferenced(SegmentId),
    /// Writes the bank's data segments with this id referring to the
    /// customer segment `number` instead of their own, for example to a
    /// segment of an earlier message (the `HKTAN` of the first step after
    /// a TAN, as python-fints learned to search for).
    Referenced {
        /// The data segments.
        segment: SegmentId,
        /// The segment number they refer to.
        number: u16,
    },
    /// Replaces, in each written segment with id `segment` (`HIRMG`,
    /// `HIRMS` or a data segment), the first occurrence of the bytes `find`
    /// by `replace`: for what the library's strict writer cannot produce,
    /// such as a control or Windows-1252 byte in a text ("insert byte X
    /// into the text of segment Y"). Syntax characters in `replace` are
    /// taken as they are.
    Bytes {
        /// The segment to edit.
        segment: SegmentId,
        /// The bytes to find, for example a return text.
        find: Vec<u8>,
        /// Their replacement.
        replace: Vec<u8>,
    },
}

impl Reshape {
    /// Adds `code` for `to` without parameters.
    pub fn add(to: Target, code: ReturnCode) -> Self {
        Self::Add { to, code, parameters: Vec::new() }
    }
}

/// The text of a code a scenario added.
const ADDED: &str = "Rueckmeldung des Testszenarios.";

/// Applies `edits` to `answer`, the answer to `request`.
pub(crate) fn apply(answer: &mut Answer, request: &Request<'_>, edits: &[Reshape]) {
    for edit in edits {
        match edit {
            Reshape::Add { to, code, parameters } => {
                let added = Code::new(code.get(), ADDED).parameters(parameters.iter().cloned());
                put(answer, request, *to, vec![added]);
            }
            Reshape::Move(code, to) => {
                let taken = take(answer, |candidate| candidate.code == code.get());
                put(answer, request, *to, taken);
            }
            Reshape::Remove(code) => drop(take(answer, |candidate| candidate.code == code.get())),
            Reshape::Clear(Target::Message) => answer.message_codes().clear(),
            Reshape::Clear(Target::Segment(id)) => {
                if let Some(number) = number(request, *id) {
                    answer.segment_codes().retain(|(reference, _)| *reference != number);
                }
            }
            Reshape::MessageCode(code) => *answer.message_codes() = vec![Code::new(code.get(), ADDED)],
            Reshape::Omit(id) => answer.omit(*id),
            Reshape::Unreferenced(id) => answer.unreference(*id),
            Reshape::Referenced { segment, number } => answer.refer(*segment, Some(*number)),
            Reshape::Bytes { segment, find, replace } => answer.patch(*segment, find.clone(), replace.clone()),
        }
    }
}

/// The number of the customer segment `id` in `request`.
fn number(request: &Request<'_>, id: SegmentId) -> Option<u16> {
    request.find(id).map(|raw| raw.head().number)
}

/// Takes every code that `matches` out of the answer, in wire order.
fn take(answer: &mut Answer, matches: impl Fn(&Code) -> bool) -> Vec<Code> {
    let mut taken = Vec::new();
    let message = answer.message_codes();
    taken.extend(message.iter().filter(|code| matches(code)).cloned());
    message.retain(|code| !matches(code));
    for (_, codes) in answer.segment_codes().iter_mut() {
        taken.extend(codes.iter().filter(|code| matches(code)).cloned());
        codes.retain(|code| !matches(code));
    }
    answer.segment_codes().retain(|(_, codes)| !codes.is_empty());
    taken
}

/// Puts `codes` where `to` says.
fn put(answer: &mut Answer, request: &Request<'_>, to: Target, codes: Vec<Code>) {
    match to {
        Target::Message => answer.message_codes().extend(codes),
        Target::Segment(id) => {
            let Some(number) = number(request, id) else { return };
            for code in codes {
                answer.segment_code(number, code);
            }
        }
    }
}
