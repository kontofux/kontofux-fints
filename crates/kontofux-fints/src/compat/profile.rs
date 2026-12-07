//! What the rules of a [`QuirkTable`] are matched against, and the
//! compatibility behaviour of one dialog that results.

use super::{Conformance, Match, ObservedBehaviour, Quirk, QuirkTable};
use crate::types::{BankCode, SegmentId};

/// What a rule is matched against: the bank of an access and what is known
/// about it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Subject<'a> {
    /// The bank.
    pub(crate) bank: &'a BankCode,
    /// The bank's name from its parameter data, once known.
    pub(crate) bank_name: Option<&'a str>,
    /// The symptoms observed for the access.
    pub(crate) observed: &'a ObservedBehaviour,
}

impl<'a> Subject<'a> {
    /// Describes an access for rule matching.
    pub(crate) fn new(bank: &'a BankCode, bank_name: Option<&'a str>, observed: &'a ObservedBehaviour) -> Self {
        Self { bank, bank_name, observed }
    }
}

impl Match {
    /// Whether the condition holds for `subject`.
    pub(crate) fn matches(&self, subject: &Subject<'_>) -> bool {
        match self {
            Self::Bank(bank) => bank == subject.bank,
            Self::BankRange { from, to } => {
                // Bank codes order by country first, so a range can only
                // contain banks of the country both ends share.
                from.country() == to.country() && (from..=to).contains(&subject.bank)
            }
            Self::BankName(text) => subject.bank_name.is_some_and(|name| name.contains(text.as_ref())),
            Self::Observed(symptom) => subject.observed.contains(symptom),
        }
    }
}

/// **Unstable:** not covered by semver (docs/API.md §2).
///
/// The compatibility behaviour of one dialog: resolved once from the table,
/// the access state and the setup, then only read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    conformance: Conformance,
    quirks: Vec<Quirk>,
}

impl Profile {
    /// Evaluates every rule of `table` against `subject` and collects the
    /// quirks of those that match, without duplicates.
    pub(crate) fn resolve(table: &QuirkTable, subject: &Subject<'_>, conformance: Conformance) -> Self {
        let mut quirks: Vec<Quirk> = Vec::new();
        for rule in table.rules().iter().filter(|rule| rule.when.matches(subject)) {
            for quirk in &rule.apply {
                if !quirks.contains(quirk) {
                    quirks.push(quirk.clone());
                }
            }
        }
        Self { conformance, quirks }
    }

    /// How deviations are treated in this dialog.
    pub fn conformance(&self) -> Conformance {
        self.conformance
    }

    /// Whether `quirk` is in effect.
    pub fn has(&self, quirk: &Quirk) -> bool {
        self.quirks.contains(quirk)
    }

    /// The highest version of `segment` the quirks allow, if they cap it.
    pub fn version_cap(&self, segment: SegmentId) -> Option<u16> {
        self.quirks
            .iter()
            .filter_map(|quirk| match quirk {
                Quirk::CapSegmentVersion { segment: capped, max } if *capped == segment => Some(*max),
                _ => None,
            })
            .min()
    }

    /// Every quirk in effect. Reported with each reply.
    pub fn quirks(&self) -> &[Quirk] {
        &self.quirks
    }
}
