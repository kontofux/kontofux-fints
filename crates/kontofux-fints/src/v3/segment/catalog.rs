//! Negotiation of segment versions (docs/ARCHITECTURE.md §5.3).

use std::collections::BTreeMap;

use super::{DecodeCx, Family, Segment, SegmentError, codec};
use crate::compat::{Conformance, Deviations, Profile};
use crate::types::SegmentId;
use crate::v3::wire::SegmentBuf;

/// What a bank offers: for every transaction the segment versions it accepts
/// and the parameter segment that describes each (Formals D.6).
///
/// Built by the engine from the bank parameter data; constructible by hand
/// for tools and test kits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    offers: BTreeMap<SegmentId, BTreeMap<u16, Option<SegmentBuf>>>,
}

impl Catalog {
    /// A catalog that offers nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that the bank accepts `version` of the request segment `id`.
    /// `parameters` is the raw parameter segment that says so, if available.
    pub fn offer(&mut self, id: SegmentId, version: u16, parameters: Option<SegmentBuf>) {
        self.offers.entry(id).or_default().insert(version, parameters);
    }

    /// The versions of `id` the bank accepts, in ascending order.
    pub fn versions(&self, id: SegmentId) -> impl Iterator<Item = u16> + '_ {
        self.offers.get(&id).into_iter().flat_map(|versions| versions.keys().copied())
    }

    /// Whether the bank accepts any version of `id`.
    pub fn offers(&self, id: SegmentId) -> bool {
        self.offers.contains_key(&id)
    }

    /// The version to use for the family `F`: the highest one that the bank
    /// offers, this crate implements and no quirk of `profile` excludes.
    /// `None` means the transaction cannot be used with this bank.
    ///
    /// A bank must answer in the version of the request (Formals B.7.4),
    /// so this choice also fixes the type of the response.
    pub fn best<F: Family>(&self, profile: &Profile) -> Option<u16> {
        let cap = profile.version_cap(F::ID).unwrap_or(u16::MAX);
        self.versions(F::ID).filter(|version| *version <= cap && F::IMPLEMENTED.contains(version)).max()
    }

    /// The raw parameter segment the bank sent for `version` of `id`.
    pub fn raw_parameters(&self, id: SegmentId, version: u16) -> Option<&SegmentBuf> {
        self.offers.get(&id)?.get(&version)?.as_ref()
    }

    /// The typed parameter segment `P`, decoded on demand. `Ok(None)` if the
    /// bank sent no such segment.
    ///
    /// The stored segment was checked when the parameter data arrived, and
    /// its deviations were reported then; it is decoded tolerantly here.
    pub fn parameters<P: Segment>(&self) -> Result<Option<P>, SegmentError> {
        let stored = self
            .offers
            .values()
            .flat_map(BTreeMap::values)
            .flatten()
            .find(|segment| segment.head().id == P::ID && segment.head().version == P::VERSION);
        let Some(stored) = stored else {
            return Ok(None);
        };
        let mut deviations = Deviations::new();
        let mut cx = DecodeCx::new(Conformance::Tolerant, &mut deviations);
        codec::from_bytes::<P>(stored.as_bytes(), &mut cx).map(|decoded| Some(decoded.segment))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::{Conformance, Match, Quirk, QuirkRule, QuirkTable, Subject};
    use crate::types::BankCode;

    crate::segment! {
        /// A segment for the tests of the catalog.
        struct Sample: "HKXMP" version 3, Request {
            flag: bool [M],
        }
    }

    enum Hkxmp {}

    impl Family for Hkxmp {
        const ID: SegmentId = SegmentId::from_static("HKXMP");
        const IMPLEMENTED: &'static [u16] = &[2, 3, 4];
    }

    fn profile(rules: Vec<Quirk>) -> Profile {
        let bank = BankCode::germany("10010010").unwrap();
        let mut table = QuirkTable::empty();
        table.push(QuirkRule::new(Match::Bank(bank.clone()), rules, "test"));
        let observed = Default::default();
        Profile::resolve(&table, &Subject { bank: &bank, bank_name: None, observed: &observed }, Conformance::Tolerant)
    }

    #[test]
    fn the_best_version_is_the_highest_common_one() {
        let mut catalog = Catalog::new();
        assert_eq!(catalog.best::<Hkxmp>(&profile(vec![])), None);
        for version in [1, 3, 4, 5] {
            catalog.offer(Hkxmp::ID, version, None);
        }
        assert!(catalog.offers(Hkxmp::ID));
        assert_eq!(catalog.versions(Hkxmp::ID).collect::<Vec<_>>(), [1, 3, 4, 5]);
        // 5 is offered but not implemented, 2 is implemented but not offered.
        assert_eq!(catalog.best::<Hkxmp>(&profile(vec![])), Some(4));
    }

    #[test]
    fn a_quirk_caps_the_version() {
        let mut catalog = Catalog::new();
        catalog.offer(Hkxmp::ID, 3, None);
        catalog.offer(Hkxmp::ID, 4, None);
        let cap = |max| profile(vec![Quirk::CapSegmentVersion { segment: Hkxmp::ID, max }]);
        assert_eq!(catalog.best::<Hkxmp>(&cap(3)), Some(3));
        assert_eq!(catalog.best::<Hkxmp>(&cap(2)), None);
        let other = Quirk::CapSegmentVersion { segment: SegmentId::from_static("HKSAL"), max: 1 };
        assert_eq!(catalog.best::<Hkxmp>(&profile(vec![other])), Some(4));
    }

    #[test]
    fn absent_parameters_are_none() {
        assert_eq!(Catalog::new().parameters::<Sample>(), Ok(None));
    }

    #[test]
    fn present_parameters_are_decoded_on_demand() {
        let mut catalog = Catalog::new();
        let stored = SegmentBuf::new(b"HKXMP:4:3+J'".to_vec(), &crate::limits::Limits::default()).unwrap();
        catalog.offer(Hkxmp::ID, 3, Some(stored));
        assert_eq!(catalog.parameters::<Sample>(), Ok(Some(Sample { flag: true })));
    }
}
