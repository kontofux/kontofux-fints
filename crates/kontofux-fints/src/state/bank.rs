//! The bank parameter data (BPD, Formals D) as the engine and the
//! application need them, built from the segments the bank sent.
//!
//! The segments are kept exactly as received and are the persisted form
//! (docs/ARCHITECTURE.md §11, rule 2): everything else here is derived from
//! them, on receipt and again on load.

use crate::compat::{Deviation, DeviationKind, Location};
use crate::types::{BankCode, Language, Protocol, SegmentId, SepaDescriptor, TanMethodId};
use crate::v3::segment::business::accounts::{HispasV1, HispasV2, HispasV3};
use crate::v3::segment::pintan::{HipinsV1, HitansV6, HitansV7};

pub(crate) use super::methods::MethodParameters;
use crate::v3::segment::{Catalog, DecodeCx, HibpaV3, HikomV4, Segment, SegmentError, codec};
use crate::v3::wire::SegmentBuf;

/// The segments of the BPD besides the parameter segments of business
/// transactions (`HIxxxS`): Formals D.2 to D.5.
const GENERAL: [SegmentId; 4] = [
    SegmentId::from_static("HIBPA"),
    SegmentId::from_static("HIKOM"),
    SegmentId::from_static("HISHV"),
    SegmentId::from_static("HIKPV"),
];

/// Whether `id` belongs to the bank parameter data: a general segment, or
/// the parameters of a business transaction, which are named after it with
/// `I` for `K` and an `S` appended (Formals D.6: `HKSAL` → `HISALS`).
pub(crate) fn is_bpd_segment(id: SegmentId) -> bool {
    GENERAL.contains(&id) || transaction_of(id).is_some()
}

/// The business transaction a parameter segment describes.
fn transaction_of(parameters: SegmentId) -> Option<SegmentId> {
    let id = parameters.as_str();
    let core = id.strip_prefix("HI")?.strip_suffix('S')?;
    if core.len() != 3 {
        return None;
    }
    SegmentId::new(&format!("HK{core}")).ok()
}

/// The bank parameter data (BPD, Formals D): what a bank offers to
/// everyone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankParameters {
    version: u16,
    bank: BankCode,
    name: String,
    protocols: Vec<Protocol>,
    max_message_len: Option<usize>,
    catalog: Catalog,
    sepa_descriptors: Vec<SepaDescriptor>,
    /// "Nationale Kontoverbindung erlaubt" of the newest `HISPAS`.
    national_accounts: Option<bool>,
    /// The version of the `HISPAS` the two values above come from.
    hispas_version: u16,
    language: Option<Language>,
    methods: Vec<MethodParameters>,
    tan_required: Vec<(SegmentId, bool)>,
    segments: Vec<SegmentBuf>,
}

impl BankParameters {
    /// The BPD version. Sent in every dialog initialisation so that the bank
    /// can tell whether an update is due.
    pub fn version(&self) -> u16 {
        self.version
    }

    /// The bank.
    pub fn bank(&self) -> &BankCode {
        &self.bank
    }

    /// The bank's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The protocol versions the bank supports (`HIBPA`).
    pub fn protocols(&self) -> &[Protocol] {
        &self.protocols
    }

    /// The largest message the bank accepts, in bytes, if it states a limit
    /// (`0`, "no restriction", is none).
    pub fn max_message_len(&self) -> Option<usize> {
        self.max_message_len
    }

    /// "Anzahl Signaturen mindestens" of the parameter segment of
    /// `transaction` in `version` [Formals D.6]: its second data element,
    /// which every parameter segment has, so it is read without knowing
    /// the segment's type. `None` without such a segment.
    pub(crate) fn min_signatures(&self, transaction: SegmentId, version: u16) -> Option<u8> {
        let segment = self.catalog.raw_parameters(transaction, version)?;
        // `HIxxxS:n:v:r+<max orders>+<min signatures>+…`: the head and the
        // two numbers contain no escape character (Formals H.1.3).
        let element = segment.as_bytes().split(|byte| *byte == b'+').nth(2)?;
        let digits = element.split(|byte| *byte == b'\'').next()?;
        std::str::from_utf8(digits).ok()?.parse().ok()
    }

    protocol_fn! {
        /// **Unstable:** not covered by semver (docs/API.md §2).
        ///
        /// The business transactions and segment versions the bank offers,
        /// as the raw parameter catalogue.
        /// [`AccessState::capabilities`](crate::state::AccessState::capabilities)
        /// answers the same questions in stable terms.
        fn catalog(&self) -> &Catalog {
            &self.catalog
        }
    }

    /// The SEPA schemas the bank accepts (`HISPAS`). A document submitted
    /// with another descriptor is refused before anything is sent.
    pub fn sepa_descriptors(&self) -> &[SepaDescriptor] {
        &self.sepa_descriptors
    }

    /// "Nationale Kontoverbindung erlaubt" of `HISPAS`: whether a `kti` may
    /// carry the national elements (`Some(false)`: IBAN and BIC only)
    /// [Messages B.3.2]. `None` without `HISPAS`.
    pub fn national_accounts_allowed(&self) -> Option<bool> {
        self.national_accounts
    }

    /// The bank's default dialog language (`HIKOM`), sent in `HKVVB` when
    /// the setup leaves the language to the bank (Formals C.3.1.3).
    pub(crate) fn language(&self) -> Option<Language> {
        self.language
    }

    /// The parameters of a two-step method the bank offers: the
    /// description in the newest `HITANS` version that has one.
    pub(crate) fn method(&self, id: TanMethodId) -> Option<&MethodParameters> {
        self.method_up_to(id, u16::MAX)
    }

    /// The description of a two-step method in the newest `HITANS` version
    /// up to `max`: a cap on `HKTAN` ([`crate::compat::Quirk::CapSegmentVersion`])
    /// selects an older description of the same method.
    pub(crate) fn method_up_to(&self, id: TanMethodId, max: u16) -> Option<&MethodParameters> {
        self.methods
            .iter()
            .filter(|method| method.id == id && method.version <= max)
            .max_by_key(|method| method.version)
    }

    /// Every two-step method the bank describes, once each, in its newest
    /// description.
    pub(crate) fn methods(&self) -> impl Iterator<Item = &MethodParameters> + '_ {
        let mut seen = Vec::new();
        self.methods.iter().filter_map(move |method| {
            if seen.contains(&method.id) {
                return None;
            }
            seen.push(method.id);
            self.method(method.id)
        })
    }

    /// Whether the parameters lack `HIPINS` or `HITANS`, without which no
    /// authenticated PIN/TAN dialog can be set up: what an anonymous dialog
    /// of some banks leaves out.
    pub(crate) fn lacks_pin_tan_parameters(&self) -> bool {
        let has = |name: &'static str| self.segments.iter().any(|segment| segment.head().id.as_str() == name);
        !has("HIPINS") || !has("HITANS")
    }

    /// Whether the bank offers strong customer authentication over FinTS: an
    /// `HKTAN` from version 6 on, the first that carries it [PINTAN B.4.3.1].
    /// A bank without one runs every dialog in the one-step procedure
    /// (security function 999) without `HKTAN`.
    pub(crate) fn offers_two_step(&self) -> bool {
        self.catalog.versions(SegmentId::from_static("HKTAN")).any(|version| version >= 6)
    }

    /// Whether `HIPINS` says that `segment` needs a TAN ("TAN erforderlich",
    /// PINTAN B.8.1); `None` if it does not list it.
    pub(crate) fn tan_required(&self, segment: SegmentId) -> Option<bool> {
        self.tan_required.iter().find(|(listed, _)| *listed == segment).map(|(_, required)| *required)
    }

    /// The segments exactly as the bank sent them.
    pub(crate) fn segments(&self) -> &[SegmentBuf] {
        &self.segments
    }

    /// Builds the parameter data from the BPD segments of one answer, or of
    /// a persisted state. `HIBPA` is required; segments that cannot be read
    /// are kept and reported as [`DeviationKind::UndecodableSegment`].
    pub(crate) fn from_segments(segments: Vec<SegmentBuf>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        let hibpa = segments
            .iter()
            .find(|segment| segment.head().id == HibpaV3::ID && segment.head().version == HibpaV3::VERSION)
            .ok_or(SegmentError::missing("HIBPA"))?;
        let hibpa = codec::from_bytes::<HibpaV3>(hibpa.as_bytes(), cx)?.segment;
        let bank = bank_code(&hibpa.bank).ok_or(SegmentError::malformed("bank"))?;
        let mut parameters = Self {
            version: u16::try_from(hibpa.bpd_version.get()).unwrap_or(u16::MAX),
            bank,
            name: hibpa.bank_name.as_str().to_owned(),
            protocols: hibpa.versions.0.iter().filter_map(|version| protocol(version.get())).collect(),
            // "Der Wert ‚0' gibt an, dass keine Restriktionen bzgl. der
            // Nachrichtengröße bestehen" (Formals D.2).
            max_message_len: hibpa
                .max_message_size
                .filter(|kib| kib.get() > 0)
                .map(|kib| usize::try_from(kib.get()).unwrap_or(usize::MAX)),
            catalog: Catalog::new(),
            sepa_descriptors: Vec::new(),
            national_accounts: None,
            hispas_version: 0,
            language: None,
            methods: Vec::new(),
            tan_required: Vec::new(),
            segments,
        };
        parameters.max_message_len = parameters.max_message_len.map(|kib| kib.saturating_mul(1024));
        parameters.derive(cx)?;
        Ok(parameters)
    }

    /// Fills the catalog and the parameters derived from single segments.
    fn derive(&mut self, cx: &mut DecodeCx<'_>) -> Result<(), SegmentError> {
        for segment in &self.segments {
            if let Some(transaction) = transaction_of(segment.head().id) {
                self.catalog.offer(transaction, segment.head().version, Some(segment.clone()));
            }
        }
        let segments = std::mem::take(&mut self.segments);
        for segment in &segments {
            if let Err(error) = self.read_one(segment, cx) {
                let head = segment.head();
                let location = Location { segment: Some(head.id), number: Some(head.number), element: None };
                cx.deviation(Deviation::new(DeviationKind::UndecodableSegment, location)).map_err(|_| error)?;
            }
        }
        self.segments = segments;
        Ok(())
    }

    fn read_one(&mut self, segment: &SegmentBuf, cx: &mut DecodeCx<'_>) -> Result<(), SegmentError> {
        let bytes = segment.as_bytes();
        match (segment.head().id.as_str(), segment.head().version) {
            ("HIKOM", 4) => self.language = Some(codec::from_bytes::<HikomV4>(bytes, cx)?.segment.default_language),
            ("HIPINS", 1) => {
                let hipins = codec::from_bytes::<HipinsV1>(bytes, cx)?.segment;
                self.tan_required = hipins
                    .parameters
                    .transactions
                    .iter()
                    .map(|transaction| (transaction.segment, transaction.tan_required))
                    .collect();
            }
            ("HITANS", 7) => {
                let hitans = codec::from_bytes::<HitansV7>(bytes, cx)?.segment;
                self.add_methods(hitans.parameters.methods.iter().map(MethodParameters::from_v7));
            }
            ("HITANS", 6) => {
                let hitans = codec::from_bytes::<HitansV6>(bytes, cx)?.segment;
                self.add_methods(hitans.parameters.methods.iter().map(MethodParameters::from_v6));
            }
            ("HISPAS", 1) => {
                let parameters = codec::from_bytes::<HispasV1>(bytes, cx)?.segment.parameters;
                self.add_sepa(1, parameters.national_accounts, parameters.formats);
            }
            ("HISPAS", 2) => {
                let parameters = codec::from_bytes::<HispasV2>(bytes, cx)?.segment.parameters;
                self.add_sepa(2, parameters.national_accounts, parameters.formats);
            }
            ("HISPAS", 3) => {
                let parameters = codec::from_bytes::<HispasV3>(bytes, cx)?.segment.parameters;
                self.add_sepa(3, parameters.national_accounts, parameters.formats);
            }
            _ => {}
        }
        Ok(())
    }

    /// Takes the SEPA parameters of `HISPAS` `version` unless a newer
    /// version gave them already.
    fn add_sepa(&mut self, version: u16, national_accounts: bool, formats: Vec<SepaDescriptor>) {
        if version >= self.hispas_version {
            self.hispas_version = version;
            self.national_accounts = Some(national_accounts);
            self.sepa_descriptors = formats;
        }
    }

    /// Adds methods. A method described in several `HITANS` versions keeps
    /// every description ([`Self::method_up_to`]); within one version the
    /// first counts.
    fn add_methods(&mut self, methods: impl Iterator<Item = MethodParameters>) {
        for method in methods {
            if !self.methods.iter().any(|known| known.id == method.id && known.version == method.version) {
                self.methods.push(method);
            }
        }
    }
}

/// The bank of a `kik`.
pub(crate) fn bank_code(kik: &crate::v3::segment::group::Kik) -> Option<BankCode> {
    BankCode::new(kik.country.get(), kik.code.as_ref()?.as_str()).ok()
}

/// The protocol of an "HBCI-Version" value.
fn protocol(version: u64) -> Option<Protocol> {
    match version {
        220 => Some(Protocol::Hbci220),
        300 => Some(Protocol::FinTs300),
        410 => Some(Protocol::FinTs410),
        _ => None,
    }
}

#[cfg(test)]
impl BankParameters {
    /// Parameter data with the given two-step methods (id, `HITANS`
    /// version) and `HKTAN` versions, nothing else.
    pub(super) fn for_test(methods: &[(u16, u16)], hktan: &[u16]) -> Self {
        let mut catalog = Catalog::new();
        for version in hktan {
            catalog.offer(SegmentId::from_static("HKTAN"), *version, None);
        }
        let method = |&(id, version): &(u16, u16)| MethodParameters {
            id: TanMethodId::new(id).unwrap(),
            profile: super::methods::MethodProfile::for_test(&format!("method {id} v{version}"), false),
            version,
            medium_required: false,
            max_polls: None,
            first_wait: std::time::Duration::ZERO,
            next_wait: std::time::Duration::ZERO,
            automatic_polling: false,
            cross_dialog: false,
        };
        Self {
            version: 1,
            bank: BankCode::new(280, "12345678").unwrap(),
            name: "Testbank".to_owned(),
            protocols: vec![Protocol::FinTs300],
            max_message_len: None,
            catalog,
            sepa_descriptors: Vec::new(),
            national_accounts: None,
            hispas_version: 0,
            language: None,
            methods: methods.iter().map(method).collect(),
            tan_required: Vec::new(),
            segments: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cap_on_hktan_selects_the_older_description_of_a_method() {
        // A method described in HITANS 6 and 7.
        let bank = BankParameters::for_test(&[(912, 6), (912, 7), (913, 7)], &[6, 7]);
        let id = TanMethodId::new(912).unwrap();
        assert_eq!(bank.method(id).map(|method| method.version), Some(7));
        assert_eq!(bank.method_up_to(id, 6).map(|method| method.version), Some(6));
        assert_eq!(bank.method_up_to(TanMethodId::new(913).unwrap(), 6), None);
        assert_eq!(
            bank.methods().map(|method| (method.id.get(), method.version)).collect::<Vec<_>>(),
            [(912, 7), (913, 7)]
        );
    }

    #[test]
    fn strong_authentication_needs_hktan_from_version_6() {
        assert!(BankParameters::for_test(&[], &[6]).offers_two_step());
        assert!(!BankParameters::for_test(&[], &[1]).offers_two_step(), "HITANS 1 only, as ING");
        assert!(!BankParameters::for_test(&[], &[]).offers_two_step());
        assert!(BankParameters::for_test(&[], &[7]).lacks_pin_tan_parameters(), "no HIPINS, no HITANS segment");
    }

    #[test]
    fn parameter_segments_name_their_transaction() {
        let id = SegmentId::from_static;
        assert_eq!(transaction_of(id("HITANS")), Some(id("HKTAN")));
        assert_eq!(transaction_of(id("HISALS")), Some(id("HKSAL")));
        assert_eq!(transaction_of(id("HIRMS")), None);
        assert_eq!(transaction_of(id("HIUPD")), None);
        assert!(is_bpd_segment(id("HIKOM")) && is_bpd_segment(id("HIPINS")));
        assert!(!is_bpd_segment(id("HISYN")) && !is_bpd_segment(id("HIUPA")));
    }

    #[test]
    fn the_signature_count_is_read_from_any_parameter_segment() {
        // [Formals D.6] "Anzahl Signaturen mindestens" is the second data
        // element of every HIxxxS, whatever version; HBCI 2.2 frames too.
        let mut bank = BankParameters::for_test(&[], &[]);
        let limits = crate::limits::Limits::default();
        for (raw, version) in [(&b"HISALS:5:5:3+1+2'"[..], 5), (&b"HISALS:6:8:3+1+1+0+J'"[..], 8)] {
            let segment = SegmentBuf::new(raw.to_vec(), &limits).unwrap();
            bank.catalog.offer(SegmentId::from_static("HKSAL"), version, Some(segment));
        }
        let hksal = SegmentId::from_static("HKSAL");
        assert_eq!(bank.min_signatures(hksal, 5), Some(2));
        assert_eq!(bank.min_signatures(hksal, 8), Some(1));
        assert_eq!(bank.min_signatures(hksal, 7), None);
    }
}
