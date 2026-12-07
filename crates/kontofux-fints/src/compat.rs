//! Standards first, tolerant by design: deviations and quirks.
//!
//! The library is strict in what it sends and tolerant in what it accepts,
//! and both halves are enumerated (docs/ARCHITECTURE.md §14):
//!
//! - A **deviation** is a named way in which *received* data may differ from
//!   the standard and still be understood. Each occurrence is reported.
//! - A **quirk** changes what the client *sends* or how a flow runs for
//!   particular banks. Quirks are data in one [`QuirkTable`]; a bank code
//!   never appears in protocol code.

use std::borrow::Cow;

mod builtin;
mod deviation;
mod profile;
mod text;

#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
pub use self::deviation::Deviations;
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use self::deviation::Deviations;
pub use self::deviation::{Deviation, DeviationKind, Location};
#[cfg(feature = "unstable-protocol")]
#[cfg_attr(docsrs, doc(cfg(feature = "unstable-protocol")))]
pub use self::profile::Profile;
#[cfg(not(feature = "unstable-protocol"))]
pub(crate) use self::profile::Profile;
pub(crate) use self::profile::Subject;
use crate::feedback::ReturnCode;
use crate::types::{BankCode, SegmentId};

/// How received data that differs from the standard is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Conformance {
    /// Every deviation is an error. For test kits, conformance runs and for
    /// checking the library's own output with its own parser.
    Strict,
    /// Every enumerated deviation is accepted and reported. Anything that is
    /// not enumerated is still an error.
    #[default]
    Tolerant,
}

/// A behaviour that must differ for particular banks.
///
/// A quirk selects among standard-conforming alternatives. A future quirk
/// that requires non-conforming output will be marked as such and apply only
/// when the application enables that class explicitly.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Quirk {
    /// Never use a version of `segment` above `max`, even if the bank's
    /// parameter data offers it.
    CapSegmentVersion {
        /// The segment kind.
        segment: SegmentId,
        /// The highest version to use.
        max: u16,
    },
    /// Do not attempt an anonymous dialog; the bank rejects it. Opening one
    /// fails before anything is sent with
    /// [`NotOffered::AnonymousDialog`](crate::error::NotOffered::AnonymousDialog);
    /// a synchronisation brings the bank parameter data instead.
    NoAnonymousDialog,
    /// Do not send a Verification of Payee request although the parameter
    /// data lists the transaction for it.
    SkipPayeeCheck,
    /// Send `HKTAN` with `segment` even where the bank's `HIPINS` says it
    /// needs no TAN: the bank demands strong authentication all the same and
    /// answers 9075 otherwise. The same applies on its own,
    /// without a rule, once the bank answered `segment` so
    /// ([`ObservedBehaviour::refused_without_authorisation`]).
    AuthoriseAlways {
        /// The business transaction.
        segment: SegmentId,
    },
}

/// A recognisable failure of a standard request, learned from a bank's
/// answer and stored in the access state.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Symptom {
    /// The request segment that failed.
    pub segment: SegmentId,
    /// Its version.
    pub version: u16,
    /// The return code the bank answered with.
    pub code: ReturnCode,
}

impl Symptom {
    /// Describes the failure of `segment` in `version` with `code`.
    pub fn new(segment: SegmentId, version: u16, code: ReturnCode) -> Self {
        Self { segment, version, code }
    }
}

/// The symptoms observed for one access so far. Part of the persisted state,
/// so that a learned rule applies from the next dialog on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservedBehaviour {
    symptoms: Vec<Symptom>,
}

impl ObservedBehaviour {
    /// Nothing observed yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a symptom. Returns `false` if it was already known.
    pub fn record(&mut self, symptom: Symptom) -> bool {
        if self.symptoms.contains(&symptom) {
            return false;
        }
        self.symptoms.push(symptom);
        true
    }

    /// Whether `symptom` was observed.
    pub fn contains(&self, symptom: &Symptom) -> bool {
        self.symptoms.contains(symptom)
    }

    /// All observed symptoms, in the order first seen.
    pub fn symptoms(&self) -> &[Symptom] {
        &self.symptoms
    }

    /// Whether the bank answered `segment` sent without `HKTAN` with 9075
    /// "Starke Kundenauthentifizierung notwendig" (Codes B.4), although its
    /// `HIPINS` exempts it: from then on the engine sends `HKTAN` with it.
    pub fn refused_without_authorisation(&self, segment: SegmentId) -> bool {
        self.symptoms.iter().any(|symptom| symptom.segment == segment && symptom.code == ReturnCode::SCA_MISSING)
    }
}

/// The condition under which a [`QuirkRule`] applies.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Match {
    /// Exactly this bank.
    Bank(BankCode),
    /// Every bank of one country whose code lies in the inclusive range.
    BankRange {
        /// The lowest bank code of the range.
        from: BankCode,
        /// The highest bank code of the range.
        to: BankCode,
    },
    /// Every bank whose name in the parameter data contains this text.
    BankName(Cow<'static, str>),
    /// Every bank for which this symptom was observed.
    Observed(Symptom),
}

/// One compatibility rule: when it applies, what it changes and why.
///
/// Rules are plain owned data, so an application can add its own at run time
/// (for example from a configuration file) next to the built-in ones. Each
/// condition and quirk has a text form ([`Match`] and [`Quirk`] implement
/// `Display` and `FromStr`), which is also what the `serde` feature reads
/// and writes:
///
/// ```text
/// when:  bank:280:12030000 | range:280:20000000:20099999 | name:<text> | observed:HKKAZ:7:9075
/// apply: cap:HKTAN:6 | no-anonymous-dialog | skip-payee-check | authorise-always:HKKAZ
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct QuirkRule {
    /// The condition.
    pub when: Match,
    /// The quirks to apply.
    pub apply: Vec<Quirk>,
    /// Why the rule exists: the observed behaviour and, ideally, the recorded
    /// dialog that proves it.
    pub note: Cow<'static, str>,
}

impl QuirkRule {
    /// A rule applying `apply` when `when` holds.
    pub fn new(when: Match, apply: Vec<Quirk>, note: impl Into<Cow<'static, str>>) -> Self {
        Self { when, apply, note: note.into() }
    }
}

/// All compatibility rules in effect: the built-in ones plus those the
/// application added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuirkTable {
    rules: Vec<QuirkRule>,
}

impl QuirkTable {
    /// No rules at all.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The rules shipped with the library. Each is added with the evidence
    /// for it (a bank's documentation, or behaviour reported by other
    /// implementations, named in its note), never on suspicion.
    pub fn builtin() -> Self {
        Self { rules: builtin::rules() }
    }

    /// Adds a rule after the existing ones.
    pub fn push(&mut self, rule: QuirkRule) {
        self.rules.push(rule);
    }

    /// The table with `rule` added after the existing ones:
    /// `QuirkTable::builtin().with(QuirkRule::new(…))`.
    #[must_use]
    pub fn with(mut self, rule: QuirkRule) -> Self {
        self.push(rule);
        self
    }

    /// The rules, in the order they are evaluated.
    pub fn rules(&self) -> &[QuirkRule] {
        &self.rules
    }
}

#[cfg(test)]
mod tests;
