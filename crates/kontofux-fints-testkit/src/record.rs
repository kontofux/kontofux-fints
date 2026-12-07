//! Recording what a transport carries, and feeding it back.
//!
//! A [`Recorder`] wraps any transport and keeps every request with its
//! answer. A [`Replay`] answers from a [`Recording`] and checks that each
//! request is exactly the recorded one ([`Compare::Exact`]), which holds
//! for recordings made with a [`crate::env::FixedClock`] and
//! [`crate::env::InsecureCountingEntropy`].
//!
//! Recordings live in memory only. A file format, a comparison modulo the
//! fields that change from run to run (dialog id, timestamps, security
//! references, system id) and the redaction that would make a recording of
//! a real bank fit to keep are future work
//! (`../kontofux-fints/docs/ARCHITECTURE.md` §17).
//!
//! **A recording of a real dialog contains the PIN and the user's banking
//! data.** `Debug` prints sizes only; recordings of a real bank are made by
//! the maintainer, by hand, never by a test (ARCHITECTURE §19).

use std::fmt;

use kontofux_fints::cancel::CancelToken;
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::{blocking, client};

use crate::error::Error;
use crate::script::{Mismatch, MismatchKind};
use crate::shared::Shared;

/// How one recorded request ended.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The bank's answer.
    Answer(Vec<u8>),
    /// The transport failed.
    Failed(Kind, Delivery),
}

/// Sizes only: an answer holds the user's data.
impl fmt::Debug for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answer(answer) => f.debug_struct("Answer").field("len", &answer.len()).finish(),
            Self::Failed(kind, delivery) => f.debug_tuple("Failed").field(kind).field(delivery).finish(),
        }
    }
}

/// One request and how it ended.
#[derive(Clone, PartialEq, Eq)]
pub struct Recorded {
    request: Vec<u8>,
    outcome: Outcome,
}

/// A request contains the PIN (and, in a recording of a real dialog, the
/// user's banking data): its bytes are overwritten before the memory is
/// freed. `black_box` keeps the compiler from dropping the
/// writes as dead stores; without `unsafe` and without a dependency this is
/// the strongest erasure the crate can do, and it does not reach copies the
/// allocator made when the vector grew.
impl Drop for Recorded {
    fn drop(&mut self) {
        self.request.fill(0);
        std::hint::black_box(&self.request);
    }
}

impl Recorded {
    /// A request and its outcome, for a recording put together by hand.
    pub fn new(request: Vec<u8>, outcome: Outcome) -> Self {
        Self { request, outcome }
    }

    /// The request as sent.
    pub fn request(&self) -> &[u8] {
        &self.request
    }

    /// The answer or the failure.
    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }
}

/// Sizes only: requests contain the PIN, answers the user's data.
impl fmt::Debug for Recorded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorded").field("request_len", &self.request.len()).field("outcome", &self.outcome).finish()
    }
}

/// The exchanges of a transport, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recording {
    exchanges: Vec<Recorded>,
}

impl Recording {
    /// A recording of these exchanges.
    pub fn new(exchanges: Vec<Recorded>) -> Self {
        Self { exchanges }
    }

    /// The exchanges in order.
    pub fn exchanges(&self) -> &[Recorded] {
        &self.exchanges
    }

    fn push(&mut self, exchange: Recorded) {
        self.exchanges.push(exchange);
    }
}

/// A transport that passes everything to `T` and records it.
#[derive(Debug)]
pub struct Recorder<T> {
    inner: T,
    recording: Shared<Recording>,
}

impl<T> Recorder<T> {
    /// Records what `inner` carries.
    pub fn new(inner: T) -> Self {
        Self { inner, recording: Shared::default() }
    }

    /// A handle that sees the recording grow, for the test to keep while
    /// the access owns the recorder.
    pub fn handle(&self) -> RecordingHandle {
        RecordingHandle(self.recording.clone())
    }

    /// The transport that was wrapped.
    pub fn into_inner(self) -> T {
        self.inner
    }

    fn note(&self, request: &[u8], result: &Result<Vec<u8>, transport::Error>) {
        let outcome = match result {
            Ok(answer) => Outcome::Answer(answer.clone()),
            Err(error) => Outcome::Failed(error.kind(), error.delivery()),
        };
        self.recording.lock().push(Recorded::new(request.to_vec(), outcome));
    }
}

/// The recording of a [`Recorder`], as it stands.
#[derive(Debug, Clone)]
pub struct RecordingHandle(Shared<Recording>);

impl RecordingHandle {
    /// A copy of what was recorded so far.
    pub fn recording(&self) -> Recording {
        self.0.lock().clone()
    }
}

impl<T: blocking::Transport> blocking::Transport for Recorder<T> {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        let result = self.inner.round_trip(request);
        self.note(request, &result);
        result
    }

    fn round_trip_cancellable(&mut self, request: &[u8], cancel: &CancelToken) -> Result<Vec<u8>, transport::Error> {
        let result = self.inner.round_trip_cancellable(request, cancel);
        self.note(request, &result);
        result
    }
}

impl<T: client::Transport> client::Transport for Recorder<T> {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        let result = self.inner.round_trip(request).await;
        self.note(request, &result);
        result
    }
}

/// How a [`Replay`] compares a request with the recorded one. A comparison
/// modulo the fields that change between runs is future work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Compare {
    /// Byte for byte.
    Exact,
}

#[derive(Debug)]
struct Position {
    recording: Recording,
    next: usize,
    mismatches: Vec<Mismatch>,
}

/// A transport that answers from a recording. Cloning shares the position.
#[derive(Debug, Clone)]
pub struct Replay {
    position: Shared<Position>,
    compare: Compare,
}

impl Replay {
    /// Replays `recording`, comparing requests as `compare` says.
    pub fn new(recording: Recording, compare: Compare) -> Self {
        Self { position: Shared::new(Position { recording, next: 0, mismatches: Vec::new() }), compare }
    }

    /// Whether every recorded exchange was replayed without a mismatch.
    ///
    /// # Errors
    ///
    /// The first mismatch, or [`MismatchKind::Unfinished`].
    pub fn finish(&self) -> Result<(), Mismatch> {
        let position = self.position.lock();
        if let Some(first) = position.mismatches.first() {
            return Err(first.clone());
        }
        match position.recording.exchanges.len().saturating_sub(position.next) {
            0 => Ok(()),
            left => Err(Mismatch::new(position.next, MismatchKind::Unfinished { left })),
        }
    }

    fn play(&self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        let mut position = self.position.lock();
        let index = position.next;
        let Some(mut recorded) = position.recording.exchanges.get(index).cloned() else {
            let mismatch = Mismatch::new(index, MismatchKind::Unexpected);
            position.mismatches.push(mismatch.clone());
            return Err(refused(Error::Mismatch(mismatch)));
        };
        let mismatch = match self.compare {
            Compare::Exact => Mismatch::compare(index, &recorded.request, request),
        };
        if let Some(mismatch) = mismatch {
            position.mismatches.push(mismatch.clone());
            return Err(refused(Error::Mismatch(mismatch)));
        }
        position.next += 1;
        match std::mem::replace(&mut recorded.outcome, Outcome::Answer(Vec::new())) {
            Outcome::Answer(answer) => Ok(answer),
            Outcome::Failed(kind, delivery) => Err(transport::Error::new(kind, delivery)),
        }
    }
}

/// The failure of a request the replay cannot answer: reported as not sent.
fn refused(error: Error) -> transport::Error {
    transport::Error::new(Kind::Other, Delivery::NotSent).with_source(error)
}

impl blocking::Transport for Replay {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.play(request)
    }
}

impl client::Transport for Replay {
    async fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        self.play(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Canned, Exchange, Expect, ScriptedTransport};
    use kontofux_fints::blocking::Transport;

    fn recorded_session() -> Recording {
        let script = ScriptedTransport::new([
            Exchange::new(Expect::Any, Canned::Answer(b"answer 1".to_vec())),
            Exchange::new(Expect::Any, Canned::Fail(Kind::Timeout, Delivery::Unknown)),
        ]);
        let mut recorder = Recorder::new(script);
        let handle = recorder.handle();
        recorder.round_trip(b"request 1").unwrap();
        recorder.round_trip(b"request 2").unwrap_err();
        handle.recording()
    }

    #[test]
    fn the_recorder_keeps_answers_and_failures() {
        let recording = recorded_session();
        assert_eq!(recording.exchanges().len(), 2);
        assert_eq!(recording.exchanges()[0].outcome(), &Outcome::Answer(b"answer 1".to_vec()));
        assert_eq!(recording.exchanges()[1].outcome(), &Outcome::Failed(Kind::Timeout, Delivery::Unknown));
    }

    #[test]
    fn an_exact_replay_gives_the_recorded_answers() {
        let mut replay = Replay::new(recorded_session(), Compare::Exact);
        assert_eq!(replay.round_trip(b"request 1").unwrap(), b"answer 1");
        assert_eq!(replay.round_trip(b"request 2").unwrap_err().delivery(), Delivery::Unknown);
        assert_eq!(replay.finish(), Ok(()));
    }

    #[test]
    fn a_replay_refuses_a_different_request() {
        let mut replay = Replay::new(recorded_session(), Compare::Exact);
        assert_eq!(replay.round_trip(b"request X").unwrap_err().delivery(), Delivery::NotSent);
        assert!(matches!(replay.finish().unwrap_err().kind(), MismatchKind::Different { offset: 8, .. }));
    }

    #[test]
    fn debug_of_a_recording_shows_no_bytes() {
        let shown = format!("{:?}", recorded_session());
        assert!(!shown.contains("request 1") && !shown.contains("answer 1"), "{shown}");
    }
}
