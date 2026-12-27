//! Every segment version this crate implements, by identifier and version:
//! for code that meets a raw segment and needs its type, such as the
//! rendering of traces ([`crate::v3::message::render`]).
//!
//! A new segment version is added here as one line.

use super::business::debit as dd;
use super::business::electronic as eks;
use super::business::securities as wp;
use super::business::{
    accounts, balance, batch, camt, exemption, instant, internal, pending, scheduled, standing, statement, transfer,
    trusted, vop,
};
use super::{DecodeCx, EncodeError, Segment, SegmentError, admin, codec, parameters, pintan, security};
use crate::compat::{Conformance, Deviations};
use crate::v3::wire::RawSegment;

/// Why a segment failed the round trip of [`round_trip`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RoundTripError {
    /// The segment, or the library's own encoding of it, does not decode
    /// strictly, or it breaks a rule its table enforces only when writing
    /// (a bank's segment is otherwise read as it comes). For the input this
    /// is expected; for the encoding it is a defect.
    Decode(SegmentError),
    /// The decoded value does not encode: a defect, a value decoded under
    /// the rules of writing must be writable.
    Encode(EncodeError),
    /// Encoding the decoded encoding gave other bytes: the canonical form
    /// is not a fixed point (a defect).
    Unstable,
}

/// Decodes `raw` strictly with `S` under the rules of writing
/// ([`DecodeCx::writable`]), encodes it, decodes and encodes that again:
/// the canonical bytes, if they are a fixed point.
fn round_trip_as<S: Segment>(raw: &RawSegment<'_, '_>) -> Result<Vec<u8>, RoundTripError> {
    let head = raw.head();
    let decode = |bytes: &[u8]| {
        let mut deviations = Deviations::new();
        let cx = &mut DecodeCx::new(Conformance::Strict, &mut deviations).writable();
        codec::from_bytes::<S>(bytes, cx).map(|decoded| decoded.segment).map_err(RoundTripError::Decode)
    };
    let mut deviations = Deviations::new();
    let first = S::decode(raw, &mut DecodeCx::new(Conformance::Strict, &mut deviations).writable())
        .map_err(RoundTripError::Decode)?;
    let encode = |segment: &S| codec::to_bytes(segment, head.number, head.reference).map_err(RoundTripError::Encode);
    let canonical = encode(&first)?;
    let again = encode(&decode(&canonical)?)?;
    if again != canonical {
        return Err(RoundTripError::Unstable);
    }
    Ok(canonical)
}

/// Declares the table and the functions that dispatch on it.
macro_rules! registry {
    ($($segment:ty),+ $(,)?) => {
        /// Whether `id` in `version` is a segment this crate implements.
        pub fn is_known(id: crate::types::SegmentId, version: u16) -> bool {
            $( (id == <$segment as Segment>::ID && version == <$segment as Segment>::VERSION) )||+
        }

        /// The segment decoded and shown through its redacting `Debug`:
        /// secret fields (PIN, TAN) removed, personal ones replaced.
        /// `None` for a segment this crate does not implement.
        pub fn describe(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Option<Result<String, SegmentError>> {
            let head = raw.head();
            $(
                if head.id == <$segment as Segment>::ID && head.version == <$segment as Segment>::VERSION {
                    return Some(<$segment as Segment>::decode(raw, cx).map(|segment| format!("{segment:?}")));
                }
            )+
            None
        }

        /// The round trip of the writer contract: `raw`
        /// decoded strictly, encoded, decoded strictly and encoded again
        /// gives the same canonical bytes, which it returns. A segment
        /// that breaks a rule its table enforces only when writing counts
        /// as one that does not decode. `None` for a segment this crate
        /// does not implement.
        pub fn round_trip(raw: &RawSegment<'_, '_>) -> Option<Result<Vec<u8>, RoundTripError>> {
            let head = raw.head();
            $(
                if head.id == <$segment as Segment>::ID && head.version == <$segment as Segment>::VERSION {
                    return Some(round_trip_as::<$segment>(raw));
                }
            )+
            None
        }

        /// Every registered segment filled with canaries, through its
        /// redacting `Debug`.
        #[cfg(test)]
        fn rendered_canaries() -> Vec<String> {
            vec![$( format!("{:?}", <$segment as super::canary::Canary>::canary()) ),+]
        }
    };
}

registry! {
    admin::HnhbkV3, admin::HnhbsV1, admin::HirmgV2, admin::HirmsV2, admin::HkidnV2, admin::HkvvbV3,
    admin::HksynV3, admin::HisynV4, admin::HkendV1, admin::HikimV2,
    parameters::HibpaV3, parameters::HikomV4, parameters::HishvV3, parameters::HiupaV4, parameters::HiupdV6,
    security::HnshkV4, security::HnshaV2, security::HnvskV3, security::HnvsdV1,
    security::HkisaV3, security::HiisaV3, security::HksakV3, security::HksspV3, security::HisspV3,
    pintan::HipinsV1, pintan::HktanV6, pintan::HktanV7, pintan::HitanV6, pintan::HitanV7, pintan::HitansV6,
    pintan::HitansV7, pintan::HktabV4, pintan::HitabV4, pintan::HitabsV4, pintan::HktabV5, pintan::HitabV5, pintan::HitabsV5,
    accounts::HkspaV1, accounts::HkspaV2, accounts::HkspaV3, accounts::HispaV1, accounts::HispaV2,
    accounts::HispaV3, accounts::HispasV1, accounts::HispasV2, accounts::HispasV3,
    balance::HksalV5, balance::HisalV5, balance::HisalsV5, balance::HksalV6, balance::HksalV7, balance::HksalV8, balance::HisalV6, balance::HisalV7, balance::HisalV8,
    balance::HisalsV6, balance::HisalsV7, balance::HisalsV8,
    statement::HkkazV5, statement::HikazV5, statement::HikazsV5, statement::HkkazV6, statement::HkkazV7, statement::HikazV6, statement::HikazV7, statement::HikazsV6,
    statement::HikazsV7,
    camt::HkcazV1, camt::HicazV1, camt::HicazsV1,
    pending::HkvmkV1, pending::HivmkV1, pending::HivmksV1,
    transfer::HkccsV1, transfer::HiccssV1,
    internal::HkcubV1, internal::HicubV1, internal::HicubsV1, internal::HkcumV1, internal::HicumsV1,
    batch::HkccmV1, batch::HiccmsV1,
    scheduled::HkcseV1, scheduled::HicseV1, scheduled::HicsesV1, scheduled::HkcsbV1, scheduled::HkcsbV2,
    scheduled::HicsbV1, scheduled::HicsbV2, scheduled::HicsbsV1, scheduled::HicsbsV2, scheduled::HkcsaV1,
    scheduled::HicsaV1, scheduled::HicsasV1, scheduled::HkcslV1, scheduled::HicslsV1,
    instant::HkipzV1, instant::HkipzV2, instant::HiipzV1, instant::HiipzV2, instant::HiipzsV1, instant::HiipzsV2,
    instant::HkipmV1, instant::HkipmV2, instant::HiipmV1, instant::HiipmV2, instant::HiipmsV1, instant::HiipmsV2,
    instant::HkipsV1, instant::HiipsV1, instant::HiipssV1,
    standing::HkcdeV1, standing::HicdeV1, standing::HicdesV1, standing::HkcdbV1, standing::HicdbV1,
    standing::HicdbsV1, standing::HkcdbV2, standing::HicdbV2, standing::HicdbsV2, standing::HkcdnV1, standing::HicdnV1, standing::HicdnsV1, standing::HkcdlV1,
    standing::HicdlsV1, standing::HkcdlV2, standing::HicdlsV2, standing::HkcduV1, standing::HicduV1, standing::HicdusV1,
    standing::HkcduV2, standing::HicduV2, standing::HicdusV2,
    vop::HkvppV1, vop::HivppV1, vop::HivppsV1, vop::HkvpaV1, vop::HivpasV1, vop::HkvooV1, vop::HivooV1,
    vop::HivoosV1,
    dd::single::HkdseV1, dd::single::HkdseV2, dd::single::HidseV1, dd::single::HidseV2, dd::single::HidsesV1,
    dd::single::HidsesV2, dd::single::HkbseV1, dd::single::HkbseV2, dd::single::HibseV1, dd::single::HibseV2,
    dd::single::HibsesV1, dd::single::HibsesV2,
    dd::batch::HkdmeV1, dd::batch::HkdmeV2, dd::batch::HidmeV1, dd::batch::HidmeV2, dd::batch::HidmesV1,
    dd::batch::HidmesV2, dd::batch::HkbmeV1, dd::batch::HkbmeV2, dd::batch::HibmeV1, dd::batch::HibmeV2,
    dd::batch::HibmesV1, dd::batch::HibmesV2,
    dd::list::HkdbsV1, dd::list::HkdbsV2, dd::list::HidbsV1, dd::list::HidbsV2, dd::list::HidbssV1,
    dd::list::HidbssV2, dd::list::HkbbsV1, dd::list::HkbbsV2, dd::list::HibbsV1, dd::list::HibbsV2,
    dd::list::HibbssV1, dd::list::HibbssV2, dd::list::HkdmbV1, dd::list::HidmbV1, dd::list::HidmbsV1,
    dd::list::HkbmbV1, dd::list::HibmbV1, dd::list::HibmbsV1,
    dd::modify::HkdsaV1, dd::modify::HidsaV1, dd::modify::HidsasV1, dd::modify::HkbsaV1, dd::modify::HibsaV1,
    dd::modify::HibsasV1,
    dd::cancel::HkdslV1, dd::cancel::HidslsV1, dd::cancel::HkbslV1, dd::cancel::HibslsV1, dd::cancel::HkdmlV1,
    dd::cancel::HidmlsV1, dd::cancel::HkbmlV1, dd::cancel::HibmlsV1,
    dd::returned::HkdsbV1, dd::returned::HidsbV1, dd::returned::HidsbsV1, dd::returned::HkdswV1,
    dd::returned::HidswsV1,
    trusted::HkpwbV1, trusted::HkpwbV2, trusted::HipwbV1, trusted::HipwbV2, trusted::HipwbsV1, trusted::HipwbsV2,
    trusted::HkpweV1, trusted::HkpweV2, trusted::HipweV1, trusted::HipweV2, trusted::HipwesV1, trusted::HipwesV2,
    trusted::HkpwaV1, trusted::HkpwaV2, trusted::HipwasV1, trusted::HipwasV2, trusted::HkpwlV1, trusted::HipwlsV1,
    exemption::HkfrdV2, exemption::HkfrdV3, exemption::HkfrdV4, exemption::HifrdV2, exemption::HifrdV3,
    exemption::HifrdV4, exemption::HifrdsV2, exemption::HifrdsV3, exemption::HifrdsV4, exemption::HkfraV1,
    exemption::HifraV1, exemption::HifrasV1, exemption::HkfrnV1, exemption::HifrnsV1, exemption::HkfrlV1,
    exemption::HifrlsV1,
    wp::depot::HkwpdV5, wp::depot::HiwpdV5, wp::depot::HiwpdsV5, wp::depot::HkwpdV6, wp::depot::HiwpdV6, wp::depot::HiwpdsV6, wp::turnovers::HkwduV4, wp::turnovers::HiwduV4, wp::turnovers::HiwdusV4, wp::turnovers::HkwduV5, wp::turnovers::HiwduV5,
    wp::turnovers::HiwdusV5, wp::order::HkwpoV5, wp::order::HiwpoV5, wp::order::HiwposV5, wp::status::HkwsoV5,
    wp::status::HiwsoV5, wp::status::HiwsosV5, wp::change::HkwoaV4, wp::change::HiwoaV4, wp::change::HiwoasV4,
    wp::cancel::HkwpsV3, wp::cancel::HiwpsV3, wp::cancel::HiwpssV3,
    eks::statement::HkekaV3, eks::statement::HkekaV4, eks::statement::HkekaV5, eks::statement::HkekaV6,
    eks::statement::HiekaV3, eks::statement::HiekaV4, eks::statement::HiekaV5, eks::statement::HiekaV6,
    eks::statement::HiekasV3, eks::statement::HiekasV4, eks::statement::HiekasV5, eks::statement::HiekasV6,
    eks::pdf::HkekpV1, eks::pdf::HkekpV2, eks::pdf::HiekpV1, eks::pdf::HiekpV2, eks::pdf::HiekpsV1, eks::pdf::HiekpsV2,
    eks::camt::HkecaV1, eks::camt::HiecaV1, eks::camt::HiecasV1,
    eks::overview::HkkauV1, eks::overview::HkkauV2, eks::overview::HkkauV3, eks::overview::HikauV1,
    eks::overview::HikauV2, eks::overview::HikauV3, eks::overview::HikausV1, eks::overview::HikausV2,
    eks::overview::HikausV3, eks::receipt::HkqtgV1, eks::receipt::HiqtgsV1,
    pintan::HkpaeV1, pintan::HipaesV1, pintan::HkpspV1, pintan::HipspsV1, pintan::HkpsaV1, pintan::HipsasV1,
    pintan::HkmtrV3, pintan::HimtrsV3, pintan::HkmtsV3, pintan::HimtssV3, pintan::HkmtfV3, pintan::HimtfsV3,
    pintan::HkmtaV3, pintan::HimtasV3, pintan::HkmtbV3, pintan::HimtbsV3,
    pintan::HktmlV2, pintan::HitmlsV2, pintan::HktauV3, pintan::HitausV3, pintan::HktsyV1, pintan::HitsysV1,
    pintan::HktauV1, pintan::HitausV1, pintan::HkmtfV1, pintan::HimtfsV1, pintan::HktmlV1, pintan::HitmlsV1,
}

#[cfg(test)]
mod tests {
    use super::super::canary::{IBAN_MARK, TEXT_MARK};
    use super::*;
    use crate::limits::Limits;
    use crate::types::SegmentId;

    #[test]
    fn every_declared_segment_version_is_registered() {
        // A forgotten segment is neither rendered nor
        // fuzzed. Every `"ID" version N` of a table declaration in the
        // sources must be known here.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/v3/segment");
        let mut missing = Vec::new();
        for (id, version) in declared(&root) {
            let known = SegmentId::new(&id).is_ok_and(|segment| is_known(segment, version));
            if !known && id != "HKXMP" {
                missing.push(format!("{id} version {version}"));
            }
        }
        assert!(missing.is_empty(), "not in the registry: {missing:?}");
    }

    /// Every `"Hxxxx" version N` in the sources below `dir`.
    fn declared(dir: &std::path::Path) -> Vec<(String, u16)> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(declared(&path));
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (index, _) in text.match_indices("\" version ") {
                let id = text.get(index.saturating_sub(5)..index).unwrap_or_default();
                let digits: String = text[index + 10..].chars().take_while(char::is_ascii_digit).collect();
                let is_id = id.starts_with('H') && id.chars().all(|c| c.is_ascii_uppercase());
                if let (true, Ok(version)) = (is_id, digits.parse()) {
                    found.push((id.to_owned(), version));
                }
            }
        }
        found
    }

    #[test]
    fn traces_show_no_free_text_outside_public_rows() {
        // Redaction is the default. Every registered
        // segment filled with canaries renders without them; only rows
        // marked `public` show their (canary-free) text.
        for rendered in rendered_canaries() {
            assert!(!rendered.contains(TEXT_MARK) && !rendered.contains(IBAN_MARK), "{rendered}");
        }
    }

    #[test]
    fn the_table_knows_identifier_and_version() {
        assert!(is_known(SegmentId::from_static("HKTAN"), 7));
        assert!(!is_known(SegmentId::from_static("HKTAN"), 5));
        assert!(!is_known(SegmentId::from_static("HKXYZ"), 1));
    }

    #[test]
    fn a_segment_is_described_without_its_secrets() {
        let bytes = b"HNSHA:5:2+654321++83427:954378'";
        let message = crate::v3::wire::parse(bytes, &Limits::default(), &mut Deviations::new()).unwrap();
        let raw = message.segment(0).unwrap();
        let mut deviations = Deviations::new();
        let text = describe(&raw, &mut DecodeCx::new(Conformance::Tolerant, &mut deviations)).unwrap().unwrap();
        assert!(text.starts_with("HnshaV2") && !text.contains("83427") && !text.contains("954378"), "{text}");
    }

    /// The round trip of the one segment in `bytes`, and whether the
    /// segment alone decodes strictly.
    fn round_trip_of(bytes: &[u8]) -> (Result<Vec<u8>, RoundTripError>, bool) {
        let message = crate::v3::wire::parse(bytes, &Limits::default(), &mut Deviations::new()).unwrap();
        let raw = message.segment(0).unwrap();
        let mut deviations = Deviations::new();
        let strict = describe(&raw, &mut DecodeCx::new(Conformance::Strict, &mut deviations)).unwrap().is_ok();
        (round_trip(&raw).unwrap(), strict)
    }

    #[test]
    fn a_bank_segment_that_breaks_a_rule_of_writing_is_refused_input_not_a_defect() {
        // Found by the fuzz target `segment_round_trip`. Some rules of a
        // table are enforced only when writing; a bank's segment that
        // breaks one is read as it comes, also strictly, and cannot be
        // written. For the round trip that is input outside the contract.
        for (bytes, field) in [
            // [Formals B.7.2] no element reference in HIRMG (a segment's rule).
            (b"HIRMG:2:2+0010:3:Nachricht entgegengenommen.'".as_slice(), "feedback"),
            // [VOP D] no actual name with a match (a group's rule).
            (b"HIVPP:5:1:3+@8@VOPID001+20261204:130000++++DE02120300000000202051::Erika Mustermann::RCVC'", "result"),
        ] {
            let (result, strict) = round_trip_of(bytes);
            assert!(strict, "read as it comes: {field}");
            assert_eq!(result, Err(RoundTripError::Decode(SegmentError::malformed(field))), "{field}");
        }
    }

    #[test]
    fn a_segment_that_keeps_the_rules_of_writing_makes_the_round_trip() {
        for bytes in [
            b"HIRMG:2:2+0010::Nachricht entgegengenommen.'".as_slice(),
            b"HIVPP:5:1:3+@8@VOPID001+20261204:130000++++DE02120300000000202051::::RCVC'",
        ] {
            assert_eq!(round_trip_of(bytes), (Ok(bytes.to_vec()), true));
        }
    }
}
