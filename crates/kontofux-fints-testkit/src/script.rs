//! A transport that plays a script: each request must be the expected one,
//! and gets the canned answer.
//!
//! For tests that pin down exact bytes: golden exchanges of the
//! specification's example dialogs, or what the engine sends for a given
//! state with a [`crate::env::FixedClock`] and
//! [`crate::env::InsecureCountingEntropy`]. A request that differs from the script
//! is not answered: the transport fails with
//! [`Delivery::NotSent`] (so
//! the library under test stays consistent) and the difference is kept as a
//! [`Mismatch`] that [`ScriptedTransport::finish`] reports, with the offset
//! of the first differing byte and both sides around it.

use std::collections::VecDeque;
use std::fmt;

use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::{blocking, client};

use crate::error::Error;
use crate::shared::Shared;

/// What a scripted request must look like.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Expect {
    /// Exactly these bytes.
    Exact(Vec<u8>),
    /// Anything: for a request whose bytes the test does not pin down.
    Any,
}

/// What the scripted transport answers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Canned {
    /// This message.
    Answer(Vec<u8>),
    /// A transport failure of this kind and delivery.
    Fail(Kind, Delivery),
}

/// One expected request and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    expect: Expect,
    canned: Canned,
}

impl Exchange {
    /// Expects `expect` and answers `canned`.
    pub fn new(expect: Expect, canned: Canned) -> Self {
        Self { expect, canned }
    }
}

/// A request that was not the one the script or the recording expected.
#[derive(Clone, PartialEq, Eq)]
pub struct Mismatch {
    exchange: usize,
    kind: MismatchKind,
}

/// How a request differed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MismatchKind {
    /// The script was finished, but another request came.
    Unexpected,
    /// The script was not finished: `left` exchanges were never asked for.
    Unfinished {
        /// How many exchanges were left.
        left: usize,
    },
    /// The request differs from the expected one. Only where and in which
    /// segment: a request contains the PIN, and a recording of a real
    /// dialog the user's banking data.
    Different {
        /// The offset of the first differing byte (the length of the shorter
        /// one if one is a prefix of the other).
        offset: usize,
        /// The identifier of the expected request's segment at `offset`
        /// (`HNSHA`), if one can be told.
        expected_segment: Option<String>,
        /// The identifier of the received request's segment at `offset`.
        found_segment: Option<String>,
    },
}

impl Mismatch {
    /// A mismatch at the `exchange`-th exchange (counted from 0).
    pub(crate) fn new(exchange: usize, kind: MismatchKind) -> Self {
        Self { exchange, kind }
    }

    /// Compares `found` with `expected`; `None` if they are equal.
    pub(crate) fn compare(exchange: usize, expected: &[u8], found: &[u8]) -> Option<Self> {
        if expected == found {
            return None;
        }
        let offset = expected.iter().zip(found).take_while(|(a, b)| a == b).count();
        let (expected_segment, found_segment) = (segment_at(expected, offset), segment_at(found, offset));
        Some(Self::new(exchange, MismatchKind::Different { offset, expected_segment, found_segment }))
    }

    /// Which exchange it happened at, counted from 0.
    pub fn exchange(&self) -> usize {
        self.exchange
    }

    /// How the request differed.
    pub fn kind(&self) -> &MismatchKind {
        &self.kind
    }
}

/// The identifier of the segment of a FinTS message that `offset` falls
/// into: the letters after the last segment end (`'` not escaped by `?`)
/// before it, up to the `:` of the segment head [Formals B.1]. `None` where
/// that is no identifier (binary data, not a FinTS message).
fn segment_at(message: &[u8], offset: usize) -> Option<String> {
    let before = message.get(..offset.min(message.len()))?;
    let start = before
        .iter()
        .enumerate()
        .rev()
        .find(|(index, byte)| **byte == b'\'' && index.checked_sub(1).and_then(|i| before.get(i)) != Some(&b'?'))
        .map_or(0, |(index, _)| index + 1);
    let head = message.get(start..)?;
    let id: Vec<u8> = head.iter().copied().take_while(|byte| *byte != b':').take(7).collect();
    let valid = (5..=6).contains(&id.len()) && id.iter().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
    valid.then(|| String::from_utf8_lossy(&id).into_owned())
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            MismatchKind::Unexpected => write!(f, "exchange {}: a request after the end of the script", self.exchange),
            MismatchKind::Unfinished { left } => {
                write!(f, "exchange {}: {left} scripted exchanges were never requested", self.exchange)
            }
            MismatchKind::Different { offset, expected_segment, found_segment } => {
                let name = |segment: &Option<String>| segment.clone().unwrap_or_else(|| "?".to_owned());
                write!(
                    f,
                    "exchange {}: the request differs at byte {offset}, in segment {} (expected {})",
                    self.exchange,
                    name(found_segment),
                    name(expected_segment)
                )
            }
        }
    }
}

/// Requests contain the PIN: `Debug` shows where they differ, not what.
impl fmt::Debug for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("Mismatch");
        debug.field("exchange", &self.exchange);
        match &self.kind {
            MismatchKind::Different { offset, .. } => debug.field("differs_at", offset),
            other => debug.field("kind", other),
        };
        debug.finish()
    }
}

#[derive(Debug, Default)]
struct Progress {
    script: VecDeque<Exchange>,
    done: usize,
    mismatches: Vec<Mismatch>,
}

/// A transport that plays a script. Cloning shares the script, so a test
/// keeps one clone to call [`Self::finish`] while the access owns another.
#[derive(Debug, Clone, Default)]
pub struct ScriptedTransport {
    progress: Shared<Progress>,
}

impl ScriptedTransport {
    /// A transport that expects `exchanges` in this order.
    pub fn new(exchanges: impl IntoIterator<Item = Exchange>) -> Self {
        Self { progress: Shared::new(Progress { script: exchanges.into_iter().collect(), ..Progress::default() }) }
    }

    /// Adds an exchange at the end of the script.
    pub fn push(&self, exchange: Exchange) {
        self.progress.lock().script.push_back(exchange);
    }

    /// How many exchanges were played.
    pub fn played(&self) -> usize {
        self.progress.lock().done
    }

    /// Whether the script was played to its end without a mismatch.
    ///
    /// # Errors
    ///
    /// The first mismatch, or [`MismatchKind::Unfinished`] if exchanges are
    /// left.
    pub fn finish(&self) -> Result<(), Mismatch> {
        let progress = self.progress.lock();
        if let Some(first) = progress.mismatches.first() {
            return Err(first.clone());
        }
        match progress.script.len() {
            0 => Ok(()),
            left => Err(Mismatch::new(progress.done, MismatchKind::Unfinished { left })),
        }
    }

    fn play(&self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        let mut progress = self.progress.lock();
        let exchange = progress.done;
        let Some(next) = progress.script.pop_front() else {
            let mismatch = Mismatch::new(exchange, MismatchKind::Unexpected);
            progress.mismatches.push(mismatch.clone());
            return Err(refused(mismatch));
        };
        if let Expect::Exact(expected) = &next.expect {
            if let Some(mismatch) = Mismatch::compare(exchange, expected, request) {
                progress.script.push_front(next);
                progress.mismatches.push(mismatch.clone());
                return Err(refused(mismatch));
            }
        }
        progress.done += 1;
        match next.canned {
            Canned::Answer(answer) => Ok(answer),
            Canned::Fail(kind, delivery) => Err(transport::Error::new(kind, delivery)),
        }
    }
}

/// The transport error for a request the script does not answer: nothing
/// was "sent", so the library under test can carry on consistently.
fn refused(mismatch: Mismatch) -> transport::Error {
    transport::Error::new(Kind::Other, Delivery::NotSent).with_source(Error::Mismatch(mismatch))
}

impl blocking::Transport for ScriptedTransport {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.play(request)
    }
}

impl client::Transport for ScriptedTransport {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.play(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kontofux_fints::blocking::Transport;

    fn answer(bytes: &[u8]) -> Canned {
        Canned::Answer(bytes.to_vec())
    }

    #[test]
    fn plays_the_script_in_order() {
        let mut transport = ScriptedTransport::new([
            Exchange::new(Expect::Exact(b"one".to_vec()), answer(b"1")),
            Exchange::new(Expect::Any, answer(b"2")),
        ]);
        assert_eq!(transport.round_trip(b"one").unwrap(), b"1");
        assert_eq!(transport.round_trip(b"whatever").unwrap(), b"2");
        assert_eq!(transport.finish(), Ok(()));
        assert_eq!(transport.played(), 2);
    }

    #[test]
    fn a_mismatch_names_the_segment_and_never_prints_the_request() {
        // A difference near `HNSHA` must not print the PIN into the
        // test log.
        let expected = b"HNHBK:1:3+x'HNSHA:5:2+1++secret-pin'".to_vec();
        let mut transport = ScriptedTransport::new([Exchange::new(Expect::Exact(expected), answer(b""))]);
        let _ = transport.round_trip(b"HNHBK:1:3+x'HNSHA:5:2+1++secret-pIn'");
        let mismatch = transport.finish().unwrap_err();
        let shown = format!("{mismatch} {mismatch:?}");
        assert!(shown.contains("HNSHA") && !shown.contains("secret"), "{shown}");
        let MismatchKind::Different { expected_segment, found_segment, .. } = mismatch.kind() else { panic!() };
        assert_eq!((expected_segment.as_deref(), found_segment.as_deref()), (Some("HNSHA"), Some("HNSHA")));
    }

    #[test]
    fn a_different_request_is_refused_as_not_sent_and_reported() {
        let mut transport =
            ScriptedTransport::new([Exchange::new(Expect::Exact(b"HKIDN:2:2+x'".to_vec()), answer(b""))]);
        let error = transport.round_trip(b"HKIDN:2:2+y'").unwrap_err();
        assert_eq!((error.kind(), error.delivery()), (Kind::Other, Delivery::NotSent));
        let mismatch = transport.finish().unwrap_err();
        assert!(matches!(mismatch.kind(), MismatchKind::Different { offset: 10, .. }), "{mismatch}");
        assert!(mismatch.to_string().contains("byte 10"));
        assert!(mismatch.to_string().contains("HKIDN"), "the segment is named");
        // The exchange is still due: the right request gets its answer.
        assert!(transport.round_trip(b"HKIDN:2:2+x'").is_ok());
    }

    #[test]
    fn requests_beyond_the_script_and_unplayed_exchanges_are_reported() {
        let transport = ScriptedTransport::new([Exchange::new(Expect::Any, answer(b""))]);
        assert!(matches!(transport.finish().unwrap_err().kind(), MismatchKind::Unfinished { left: 1 }));
        let mut empty = ScriptedTransport::default();
        assert!(empty.round_trip(b"x").is_err());
        assert!(matches!(empty.finish().unwrap_err().kind(), MismatchKind::Unexpected));
    }

    #[test]
    fn canned_failures_are_passed_on() {
        let mut transport =
            ScriptedTransport::new([Exchange::new(Expect::Any, Canned::Fail(Kind::Timeout, Delivery::Unknown))]);
        let error = transport.round_trip(b"x").unwrap_err();
        assert_eq!((error.kind(), error.delivery()), (Kind::Timeout, Delivery::Unknown));
    }

    #[test]
    fn debug_does_not_show_request_bytes() {
        let mismatch = Mismatch::compare(0, b"PIN:12345", b"PIN:54321").unwrap();
        assert!(!format!("{mismatch:?}").contains("12345"));
    }
}
