//! The segments of the PIN/TAN security procedure (PINTAN): PIN/TAN
//! information in the BPD (HIPINS, B.8.1), the two-step procedure (HKTAN,
//! HITAN, HITANS, B.5) and the list of TAN media (HKTAB, HITAB, HITABS,
//! C.3.1, versions 4 and 5), and the management of PIN and TAN media (PINTAN C.1 to C.3):
//! PIN change, lock and unlock (`pin`), mobile phones and the removal of
//! media (`mobile`), TAN generators (`generator`), and the first versions
//! of three of them that Sparkassen still offer (`older`, PINTAN E.2).
//!
//! HKTAN is a business transaction in the BPD and UPD but counts as an
//! administrative segment for "Maximale Anzahl Aufträge" (PINTAN B.5).

mod generator;
mod media;
mod methods;
mod mobile;
mod older;
mod pin;
mod tan;

pub use self::generator::{ActivationParameters, CardId, HitausV3, HitsysV1, HktauV3, HktsyV1, SyncParameters};
pub use self::media::{
    HitabV4, HitabV5, HitabsV4, HitabsV5, Hktab, HktabV4, HktabV5, TanMedium, TanMediumClass, TanMediumKind,
    TanMediumStatus, TanMediumV4, TanUsageOption,
};
pub use self::methods::{
    AccountRequirement, HitansV6, HitansV7, InitMode, MultiTanTiming, OrderHashMethod, ProcessVariant, Requirement,
    TanFormat, TwoStepMethodV6, TwoStepMethodV7, TwoStepParametersV6, TwoStepParametersV7,
};
pub use self::mobile::{
    HimtasV3, HimtbsV3, HimtfsV3, HimtrsV3, HimtssV3, HitmlsV2, HkmtaV3, HkmtbV3, HkmtfV3, HkmtrV3, HkmtsV3, HktmlV2,
    MediumRemoval, MobileParameters,
};
pub use self::older::{ActivationParametersV1, HimtfsV1, HitausV1, HitmlsV1, HkmtfV1, HktauV1, HktmlV1};
pub use self::pin::{HipaesV1, HipsasV1, HipspsV1, HkpaeV1, HkpsaV1, HkpspV1};
pub use self::tan::{ChallengeClassParameters, ChallengeValidity, HhdUcResponse, HitanV6, HitanV7, HktanV6, HktanV7};

use super::Family;
use super::element::{An, Num};
use crate::types::SegmentId;

code_enum! {
    /// TAN-Prozess (PINTAN D, element version 2). Version 1 (HKTAN and HITAN
    /// version 6) lacks `S`: those segments refuse it when reading and
    /// writing.
    pub enum TanProcess {
        /// Process variant 1: order hash first, order with TAN second.
        One = "1",
        /// Second step of variant 2: the TAN for an order sent before.
        Two = "2",
        /// First step of variant 2 for the second or third TAN of an order.
        Three = "3",
        /// First step of variant 2: HKTAN sent with the order.
        Four = "4",
        /// Status request of a decoupled approval (version 2 only).
        Status = "S",
    }
}

crate::group! {
    /// Geschäftsvorfallspezifische PIN/TAN-Informationen (PINTAN D): whether a
    /// transaction needs a TAN.
    #[derive(Clone, PartialEq, Eq)]
    pub struct PinTanTransaction {
        /// Segmentkennung (`an ..6`, M): the request segment.
        segment: SegmentId [M],
        /// TAN erforderlich (`jn`, M).
        tan_required: bool [M],
    }
}

crate::group! {
    /// Parameter PIN/TAN-spezifische Informationen (PINTAN B.8.1).
    #[derive(Clone, PartialEq, Eq)]
    pub struct PinTanParameters {
        /// Minimale PIN-Länge (`num ..2`, O).
        min_pin_len: Option<Num<2>> [O],
        /// Maximale PIN-Länge (`num ..2`, O).
        max_pin_len: Option<Num<2>> [O],
        /// Maximale TAN-Länge (`num ..2`, O).
        max_tan_len: Option<Num<2>> [O],
        /// Text zur Belegung der Benutzerkennung (`an ..30`, O).
        user_id_text: Option<An<30>> [O],
        /// Text zur Belegung der Kunden-ID (`an ..30`, O).
        customer_id_text: Option<An<30>> [O],
        /// Geschäftsvorfallspezifische PIN/TAN-Informationen (O, up to 999):
        /// the transactions that may be secured with PIN/TAN at all.
        transactions: Vec<PinTanTransaction> [O *999 skippable],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// PIN/TAN-spezifische Informationen, PINTAN B.8.1. Its presence in the
    /// BPD is what says that the bank supports PIN/TAN.
    HipinsV1: "HIPINS" version 1, PinTanParameters
}

/// HKTAN, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hktan {
    /// Version 6: strong customer authentication (PINTAN B.5.1).
    V6(HktanV6),
    /// Version 7: additionally decoupled approval (PINTAN B.5.2).
    V7(HktanV7),
}

impl Family for Hktan {
    const ID: SegmentId = SegmentId::from_static("HKTAN");
    const IMPLEMENTED: &'static [u16] = &[6, 7];
}

/// HITAN, all implemented versions: the answer has the version of the request
/// (Formals B.7.4).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hitan {
    /// Version 6.
    V6(HitanV6),
    /// Version 7.
    V7(HitanV7),
}

impl Family for Hitan {
    const ID: SegmentId = SegmentId::from_static("HITAN");
    const IMPLEMENTED: &'static [u16] = &[6, 7];
}

/// HITANS, all implemented versions. A bank may send several, each listing
/// the TAN methods usable with that HKTAN version (PINTAN B.5.1).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hitans {
    /// Version 6.
    V6(HitansV6),
    /// Version 7.
    V7(HitansV7),
}

impl Family for Hitans {
    const ID: SegmentId = SegmentId::from_static("HITANS");
    const IMPLEMENTED: &'static [u16] = &[6, 7];
}

/// HKTAU, all implemented versions: TAN-Generator an- bzw. ummelden.
#[derive(Debug)]
#[non_exhaustive]
pub enum Hktau {
    /// Version 1 (PINTAN E.2.2.1).
    V1(HktauV1),
    /// Version 3 (PINTAN C.3.2).
    V3(HktauV3),
}

impl Family for Hktau {
    const ID: SegmentId = SegmentId::from_static("HKTAU");
    const IMPLEMENTED: &'static [u16] = &[1, 3];
}

/// HKMTF, all implemented versions: Mobilfunkverbindung freischalten.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkmtf {
    /// Version 1 (PINTAN E.2.3.2.1).
    V1(HkmtfV1),
    /// Version 3 (PINTAN C.3.4.2.1).
    V3(HkmtfV3),
}

impl Family for Hkmtf {
    const ID: SegmentId = SegmentId::from_static("HKMTF");
    const IMPLEMENTED: &'static [u16] = &[1, 3];
}

/// HKTML, all implemented versions: TAN-Medium deaktivieren oder löschen.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hktml {
    /// Version 1 (PINTAN E.2.3.4.1).
    V1(HktmlV1),
    /// Version 2 (PINTAN C.3.4.4.1).
    V2(HktmlV2),
}

impl Family for Hktml {
    const ID: SegmentId = SegmentId::from_static("HKTML");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}
