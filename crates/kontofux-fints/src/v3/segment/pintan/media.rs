//! Anzeige der verfügbaren TAN-Medien: HKTAB, HITAB and HITABS in versions 4
//! and 5 (PINTAN E.2.1.4, C.3.1.1).
//!
//! Deutsche Bank offers versions 2 and 4 only, Sparkassen 2 to 4. Version 4
//! lists media without "Sicherheitsfunktion, kodiert" (TAN-Medium-Liste
//! version 4) and knows no bilateral class `B`.

use crate::types::{Date, SegmentId, TanMediumName};
use crate::v3::segment::Family;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::group::{Kti, Ktv};

code_enum! {
    /// TAN-Medium-Art, element version 2 (PINTAN D): which media to list.
    pub enum TanMediumKind {
        /// All media.
        All = "0",
        /// Active media.
        Active = "1",
        /// Available media.
        Available = "2",
    }
}

code_enum! {
    /// TAN-Medium-Klasse, element version 4 (PINTAN D).
    pub enum TanMediumClass {
        /// All media.
        All = "A",
        /// TAN list.
        List = "L",
        /// TAN generator (HHD).
        Generator = "G",
        /// Mobile phone with mobileTAN.
        Mobile = "M",
        /// Secoder.
        Secoder = "S",
        /// Bilaterally agreed.
        Bilateral = "B",
    }
}

code_enum! {
    /// Status of a TAN medium (PINTAN D).
    pub enum TanMediumStatus {
        /// Active.
        Active = "1",
        /// Available: must be activated before use.
        Available = "2",
        /// Active follow-up card.
        ActiveFollowUp = "3",
        /// Available follow-up card.
        AvailableFollowUp = "4",
    }
}

code_enum! {
    /// TAN-Einsatzoption (PINTAN D): how many media may be used at a time.
    pub enum TanUsageOption {
        /// All active media in parallel.
        AllActive = "0",
        /// Exactly one medium at a time.
        One = "1",
        /// One mobile phone and one TAN generator in parallel.
        PhoneAndGenerator = "2",
    }
}

crate::group! {
    /// TAN-Medium-Liste, element version 5 (PINTAN D): one TAN medium. Which
    /// elements are set depends on the class.
    #[derive(Clone, PartialEq, Eq)]
    pub struct TanMedium {
        /// TAN-Medium-Klasse (`code 1`, M).
        class: TanMediumClass [M],
        /// Status (`code 1`, M).
        status: TanMediumStatus [M],
        /// Sicherheitsfunktion, kodiert (`num 3`, C: M for class `B`, N
        /// otherwise).
        security_function: Option<Num<3>> [O],
        /// Kartennummer (`id`, C: M for class `G`, N otherwise).
        card_number: Option<An<30>> [O],
        /// Kartenfolgenummer (`id`, C: M for class `G`, N otherwise).
        card_sequence: Option<An<30>> [O],
        /// Kartenart (`num ..2`, C: O for class `G`, N otherwise).
        card_kind: Option<Num<2>> [O],
        /// Kontoverbindung Auftraggeber (`ktv`, C: O for class `G`, N otherwise).
        account: Option<Ktv> [O],
        /// gültig ab (`dat`, C: O for class `G`, N otherwise).
        valid_from: Option<Date> [O],
        /// gültig bis (`dat`, C: O for class `G`, N otherwise).
        valid_until: Option<Date> [O],
        /// TAN-Listennummer (`an ..20`, C: M for class `L`, N otherwise).
        list_number: Option<An<20>> [O],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C: M for class `M`, O
        /// otherwise).
        name: Option<TanMediumName> [O],
        /// Mobiltelefonnummer, verschleiert (`an ..35`, C: O for class `M`, N
        /// otherwise).
        phone_masked: Option<An<35>> [O],
        /// Mobiltelefonnummer (`an ..35`, C: O for class `M`, N otherwise).
        phone: Option<An<35>> [O],
        /// SMS-Abbuchungskonto (`kti`, C: O for class `M`, N otherwise).
        sms_account: Option<Kti> [O],
        /// Anzahl freie TANs (`num ..3`, O).
        free_tans: Option<Num<3>> [O],
        /// Letzte Benutzung (`dat`, O).
        last_used: Option<Date> [O],
        /// Freigeschaltet am (`dat`, O).
        activated_on: Option<Date> [O],
    }
}

crate::group! {
    /// TAN-Medium-Liste, element version 4 (PINTAN D): one TAN medium, as
    /// version 5 without "Sicherheitsfunktion, kodiert".
    #[derive(Clone, PartialEq, Eq)]
    pub struct TanMediumV4 {
        /// TAN-Medium-Klasse (`code 1`, M: element version 3, no `B`).
        class: TanMediumClass [M],
        /// Status (`code 1`, M).
        status: TanMediumStatus [M],
        /// Kartennummer (`id`, C: M for class `G`, N otherwise).
        card_number: Option<An<30>> [O],
        /// Kartenfolgenummer (`id`, C: M for class `G`, N otherwise).
        card_sequence: Option<An<30>> [O],
        /// Kartenart (`num ..2`, C: O for class `G`, N otherwise).
        card_kind: Option<Num<2>> [O],
        /// Kontoverbindung Auftraggeber (`ktv`, C: O for class `G`, N otherwise).
        account: Option<Ktv> [O],
        /// gültig ab (`dat`, C: O for class `G`, N otherwise).
        valid_from: Option<Date> [O],
        /// gültig bis (`dat`, C: O for class `G`, N otherwise).
        valid_until: Option<Date> [O],
        /// TAN-Listennummer (`an ..20`, C: M for class `L`, N otherwise).
        list_number: Option<An<20>> [O],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C: M for class `M`, O
        /// otherwise).
        name: Option<TanMediumName> [O],
        /// Mobiltelefonnummer, verschleiert (`an ..35`, C: O for class `M`, N
        /// otherwise).
        phone_masked: Option<An<35>> [O],
        /// Mobiltelefonnummer (`an ..35`, C: O for class `M`, N otherwise).
        phone: Option<An<35>> [O],
        /// SMS-Abbuchungskonto (`kti`, C: O for class `M`, N otherwise).
        sms_account: Option<Kti> [O],
        /// Anzahl freie TANs (`num ..3`, O).
        free_tans: Option<Num<3>> [O],
        /// Letzte Benutzung (`dat`, O).
        last_used: Option<Date> [O],
        /// Freigeschaltet am (`dat`, O).
        activated_on: Option<Date> [O],
    }
}

crate::segment! {
    /// TAN-Generator/Liste anzeigen Bestand, version 4: PINTAN E.2.1.4 a.
    pub struct HktabV4: "HKTAB" version 4, Request {
        /// TAN-Medium-Art (`code 1`, M).
        kind: TanMediumKind [M],
        /// TAN-Medium-Klasse (`code 1`, M: element version 3, `A`, `L`, `G`,
        /// `M`, `S`).
        class: TanMediumClass [M],
    }
}

crate::segment! {
    /// TAN-Generator/Liste anzeigen Bestand Rückmeldung, version 4: PINTAN
    /// E.2.1.4 b.
    pub struct HitabV4: "HITAB" version 4, Response {
        /// TAN-Einsatzoption (`code 1`, M).
        usage: TanUsageOption [M],
        /// TAN-Medium-Liste (O, up to 99, element version 4).
        media: Vec<TanMediumV4> [O *99 personal skippable],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Generator/Liste anzeigen Bestand Parameter, version 4: PINTAN
    /// E.2.1.4 c, without transaction-specific parameters.
    HitabsV4: "HITABS" version 4
}

crate::segment! {
    /// TAN-Generator/Liste anzeigen Bestand, version 5: PINTAN C.3.1.1 a.
    pub struct HktabV5: "HKTAB" version 5, Request {
        /// TAN-Medium-Art (`code 1`, M).
        kind: TanMediumKind [M],
        /// TAN-Medium-Klasse (`code 1`, M).
        class: TanMediumClass [M],
    }
}

crate::segment! {
    /// TAN-Generator/Liste anzeigen Bestand Rückmeldung, version 5: PINTAN
    /// C.3.1.1 b.
    pub struct HitabV5: "HITAB" version 5, Response {
        /// TAN-Einsatzoption (`code 1`, M).
        usage: TanUsageOption [M],
        /// TAN-Medium-Liste (O, up to 99).
        media: Vec<TanMedium> [O *99 personal skippable],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Generator/Liste anzeigen Bestand Parameter, version 5: PINTAN
    /// C.3.1.1 c. "Geschäftsvorfallspezifische Parameter existieren nicht":
    /// only the three elements of Formals D.6.
    HitabsV5: "HITABS" version 5
}

/// HKTAB, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hktab {
    /// Version 4 (PINTAN E.2.1.4).
    V4(HktabV4),
    /// Version 5 (PINTAN C.3.1.1).
    V5(HktabV5),
}

impl Family for Hktab {
    const ID: SegmentId = SegmentId::from_static("HKTAB");
    const IMPLEMENTED: &'static [u16] = &[4, 5];
}
