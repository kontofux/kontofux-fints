//! Verwalten von Mobilfunkverbindungen and TAN-Medien (PINTAN C.3.4):
//! registrieren (HKMTR, HIMTRS 3), freischalten (HKMTF, HIMTFS 3), ändern
//! (HKMTA, HIMTAS 3) and Deaktivieren / Löschen (HKTML, HITMLS 2).
//!
//! None of them has a response segment. A registration may be answered
//! with 3939 ("SMS-Freischaltcode wurde versendet"): the phone is then
//! activated with the code the bank sent by another way (HKMTF).
//!
//! # Two identifiers for one transaction
//!
//! "Dieser Geschäftsvorfall kann auch mit der Segmentkennung HKMTS [HKMTB]
//! verwendet werden": a bank may offer the registration and the change
//! twice, under `HKMTR` and `HKMTS` and under `HKMTA` and `HKMTB`, with
//! different "SMS-Abbuchungskonto erforderlich", and the UPD say which of
//! them the user may use [PINTAN C.3.4.1.1, C.3.4.3.1]. The second
//! identifiers have the same table; their parameter segments are named by
//! the rule of Formals D.6 (`HIMTSS`, `HIMTBS`), which the specification
//! does not spell out.
//!
//! # Names the specification spells two ways
//!
//! The parameter segment of HKTML is `HITMLS` in its chapter (PINTAN
//! C.3.4.4.1 c) and `HIMTLS` in the segment overview (PINTAN F.1, rows 33
//! and 34, "Mobilfunkverbindung löschen Parameter"). The chapter's name is
//! the one that follows the rule of Formals D.6 (`HI` + the three letters of
//! the request + `S`) and is the one implemented.

use super::media::TanMediumClass;
use crate::types::TanMediumName;
use crate::v3::segment::element::{An, SecretAn};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

/// "TAN-Medium-Klasse: M, B" of the phone segments [PINTAN C.3.4.1.1 a),
/// C.3.4.2.1 a), C.3.4.3.1 a)]: a mobile phone or a bilaterally agreed
/// medium.
fn phone_class(class: TanMediumClass) -> Result<(), Violation> {
    match class {
        TanMediumClass::Mobile | TanMediumClass::Bilateral => Ok(()),
        _ => Err(Violation::invalid("class")),
    }
}

code_enum! {
    /// Deaktivieren/Löschen, element version 1 (PINTAN D).
    pub enum MediumRemoval {
        /// Deaktivieren: the medium goes from "aktiv" to "verfügbar".
        Deactivate = "D",
        /// Löschen: the medium is removed from the list, irrevocably.
        Delete = "L",
    }
}

crate::group! {
    /// Parameter Mobilfunkverbindung registrieren and ändern, DEG version 2
    /// (PINTAN D): HIMTRS 3 and HIMTAS 3.
    #[derive(Clone, PartialEq, Eq)]
    pub struct MobileParameters {
        /// SMS-Abbuchungskonto erforderlich (`jn`, M): the request names
        /// the account the SMS fees are charged to.
        sms_account_required: bool [M],
        /// Zustimmung zur Kontaktaufnahme unterstützt (`jn`, M): the
        /// request states whether the bank may contact the user through the
        /// medium.
        contact_consent_supported: bool [M],
    }
}

/// Declares a registration segment and its parameter segment: `HKMTR`
/// and `HIMTRS`, or the same transaction under its second identifier.
macro_rules! registration {
    ($request:ident: $id:literal, $parameters:ident: $parameters_id:literal, $doc:literal) => {
        crate::segment! {
            #[doc = $doc]
            pub struct $request: $id version 3, Request, check = phone_rules {
                /// TAN-Medium-Klasse (`code 1`, M): `M` or `B`.
                class: TanMediumClass [M],
                /// Mobiltelefonnummer (`an ..35`, M): national notation, the
                /// digits agreed with the bank.
                phone: An<35> [M personal],
                /// Bezeichnung des TAN-Mediums (`an ..32`, M).
                name: TanMediumName [M],
                /// SMS-Abbuchungskonto (`kti`, C): M if "SMS-Abbuchungskonto
                /// erforderlich" (BPD) = `J`, O otherwise.
                sms_account: Option<Kti> [C personal],
                /// Kontaktaufnahme durch Kreditinstitut erlaubt (`jn`, C): M if
                /// "Zustimmung zur Kontaktaufnahme unterstützt" (BPD) = `J`, O
                /// otherwise; absent means N.
                contact_allowed: Option<bool> [C],
            }
        }

        crate::v3::segment::parameters::parameter_segment! {
            /// The parameters of the registration of the same identifier:
            /// PINTAN C.3.4.1.1 c.
            $parameters: $parameters_id version 3, MobileParameters
        }
    };
}

registration!(
    HkmtrV3: "HKMTR",
    HimtrsV3: "HIMTRS",
    "Mobilfunkverbindung registrieren, version 3: PINTAN C.3.4.1.1 a."
);
registration!(
    HkmtsV3: "HKMTS",
    HimtssV3: "HIMTSS",
    "Mobilfunkverbindung registrieren under its second identifier, version 3: PINTAN C.3.4.1.1 (\"kann auch mit \
     der Segmentkennung HKMTS verwendet werden\")."
);

crate::segment! {
    /// Mobilfunkverbindung freischalten, version 3: PINTAN C.3.4.2.1 a.
    pub struct HkmtfV3: "HKMTF" version 3, Request, check = phone_rules {
        /// TAN-Medium-Klasse (`code 1`, M): `M` or `B`.
        class: TanMediumClass [M],
        /// Bezeichnung des TAN-Mediums (`an ..32`, M).
        name: TanMediumName [M],
        /// Freischaltcode (`an ..64`, M, element version 2): the code the
        /// bank sent by another way (SMS, letter).
        activation_code: SecretAn<64> [M secret],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Mobilfunkverbindung freischalten Parameter, version 3: PINTAN
    /// C.3.4.2.1 c. "Geschäftsvorfallspezifische Parameter existieren nicht."
    HimtfsV3: "HIMTFS" version 3
}

/// Declares a change segment and its parameter segment: `HKMTA` and
/// `HIMTAS`, or the same transaction under its second identifier.
macro_rules! change {
    ($request:ident: $id:literal, $parameters:ident: $parameters_id:literal, $doc:literal) => {
        crate::segment! {
            #[doc = $doc]
            pub struct $request: $id version 3, Request, check = phone_rules {
                /// TAN-Medium-Klasse (`code 1`, M): `M` or `B`.
                class: TanMediumClass [M],
                /// Mobiltelefonnummer (`an ..35`, M).
                phone: An<35> [M personal],
                /// Bezeichnung des TAN-Mediums alt (`an ..32`, M): an existing,
                /// activated medium.
                old_name: TanMediumName [M],
                /// Bezeichnung des TAN-Mediums neu (`an ..32`, M).
                new_name: TanMediumName [M],
                /// SMS-Abbuchungskonto (`kti`, O; M if "SMS-Abbuchungskonto
                /// erforderlich" (BPD) = `J`).
                sms_account: Option<Kti> [O personal],
                /// Kontaktaufnahme durch Kreditinstitut erlaubt (`jn`, C).
                contact_allowed: Option<bool> [C],
            }
        }

        crate::v3::segment::parameters::parameter_segment! {
            /// The parameters of the change of the same identifier: PINTAN
            /// C.3.4.3.1 c.
            $parameters: $parameters_id version 3, MobileParameters
        }
    };
}

change!(HkmtaV3: "HKMTA", HimtasV3: "HIMTAS", "Mobilfunkverbindung ändern, version 3: PINTAN C.3.4.3.1 a.");
change!(
    HkmtbV3: "HKMTB",
    HimtbsV3: "HIMTBS",
    "Mobilfunkverbindung ändern under its second identifier, version 3: PINTAN C.3.4.3.1 (\"kann auch mit der \
     Segmentkennung HKMTB verwendet werden\")."
);

crate::segment! {
    /// TAN-Medium deaktivieren oder löschen, version 2: PINTAN C.3.4.4.1 a.
    pub struct HktmlV2: "HKTML" version 2, Request, check = hktml_rules {
        /// TAN-Medium-Klasse (`code 1`, M): `G` removes the active
        /// combination of generator and card.
        class: TanMediumClass [M],
        /// TAN-Listennummer (`an ..20`, C): M for class `L`, N otherwise.
        list_number: Option<An<20>> [C],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C): M for classes `M`
        /// and `B`, N otherwise.
        name: Option<TanMediumName> [C],
        /// Deaktivieren/Löschen (`code 1`, M).
        removal: MediumRemoval [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Medium deaktivieren oder löschen Parameter, version 2: PINTAN
    /// C.3.4.4.1 c.
    HitmlsV2: "HITMLS" version 2
}

/// The phone segments, for their rule on the medium class.
trait PhoneClass {
    fn class(&self) -> TanMediumClass;
}

macro_rules! phone_class {
    ($($segment:ty),+) => {
        $(impl PhoneClass for $segment {
            fn class(&self) -> TanMediumClass {
                self.class
            }
        })+
    };
}

phone_class!(HkmtrV3, HkmtsV3, HkmtaV3, HkmtbV3, HkmtfV3);

fn phone_rules<S: PhoneClass>(segment: &S, _: Direction) -> Result<(), Violation> {
    phone_class(segment.class())
}

/// [PINTAN C.3.4.4.1 a)] TAN-Listennummer "M: TAN-Medium-Klasse = L, N:
/// sonst"; Bezeichnung des TAN-Mediums "M: TAN-Medium-Klasse = M oder B,
/// N: sonst".
fn hktml_rules(hktml: &HktmlV2, _: Direction) -> Result<(), Violation> {
    let list = hktml.class == TanMediumClass::List;
    let named = matches!(hktml.class, TanMediumClass::Mobile | TanMediumClass::Bilateral);
    match (list, hktml.list_number.is_some()) {
        (true, false) => return Err(Violation::missing("list_number")),
        (false, true) => return Err(Violation::not_allowed("list_number")),
        _ => {}
    }
    match (named, hktml.name.is_some()) {
        (true, false) => Err(Violation::missing("name")),
        (false, true) => Err(Violation::not_allowed("name")),
        _ => Ok(()),
    }
}
