//! The first versions of the TAN-medium management segments, from the
//! archive of the specification [PINTAN E.2]: TAN-Generator / TAN-Liste
//! an- bzw. ummelden (HKTAU, HITAUS 1, E.2.2.1), Mobilfunkverbindung
//! freischalten (HKMTF, HIMTFS 1, E.2.3.2.1) and Deaktivieren / Löschen von
//! TAN-Medien (HKTML, HITMLS 1, E.2.3.4.1).
//!
//! Sparkassen still offer exactly these versions (`HITAUS` 1, `HIMTFS` 1,
//! `HITMLS` 1 in their parameter data): the operations
//! choose them by version negotiation like every older version.
//!
//! # The parameter segment HITAUS 1
//!
//! The archive gives the head of HITAUS 1 but no table [PINTAN E.2.2.1 c)].
//! HITAUS 2 and 3 are the three elements of Formals D.6 followed by
//! "Parameter TAN-Generator an- bzw. ummelden" in the version of the same
//! number [PINTAN E.2.2.2 c), C.3.2 c), D]; HITAUS 1 is read the same way,
//! with that group in version 1.

use std::fmt;

use super::generator::{CardId, check_head, read_tan, write_tan};
use super::media::TanMediumClass;
use super::mobile::MediumRemoval;
use crate::types::{SegmentId, Tan, TanMediumName};
use crate::v3::segment::element::{An, Num, SecretAn};
use crate::v3::segment::field::{Direction, Reader, Slot, UNBOUNDED, Violation};
use crate::v3::segment::{DecodeCx, EncodeError, Role, Segment, SegmentError, SegmentWriter};
use crate::v3::wire::RawSegment;

/// TAN-Generator / TAN-Liste an- bzw. ummelden, version 1: PINTAN E.2.2.1 a.
///
/// Written by hand rather than with [`segment!`](crate::segment): the TAN
/// is a secret, neither cloned nor compared.
pub struct HktauV1 {
    /// TAN-Generator/-Liste (`an 1`, M): `G` or `L`.
    pub class: TanMediumClass,
    /// Kartennummer (`id`, C): M for `G`, N otherwise.
    pub card_number: Option<CardId>,
    /// Kartenfolgenummer (`id`, C): M for `G` with "Eingabe
    /// Kartenfolgenummer J/N" (BPD) = `J`, N otherwise.
    pub card_sequence: Option<CardId>,
    /// TAN-Listennummer (`an ..20`, C): for `L` only; without it the
    /// current list is meant.
    pub list_number: Option<An<20>>,
    /// ATC (`num ..5`, C): M for `G` with "Eingabe von ATC und TAN
    /// erforderlich" (BPD) = `J`, N otherwise.
    pub atc: Option<Num<5>>,
    /// TAN (`an ..99`, C): as the ATC.
    pub tan: Option<Tan>,
}

impl fmt::Debug for HktauV1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HktauV1")
            .field("class", &self.class)
            .field("card_number", &self.card_number.as_ref().map(|_| "<personal>"))
            .field("card_sequence", &self.card_sequence)
            .field("list_number", &self.list_number)
            .field("atc", &self.atc)
            .field("tan", &self.tan.as_ref().map(|_| "<secret>"))
            .finish()
    }
}

#[cfg(test)]
impl crate::v3::segment::canary::Canary for HktauV1 {
    fn canary() -> Self {
        use crate::v3::segment::canary::Canary;
        Self {
            class: TanMediumClass::Generator,
            card_number: Canary::canary(),
            card_sequence: Canary::canary(),
            list_number: None,
            atc: Canary::canary(),
            tan: Some(Tan::new("\u{a7}".repeat(6))),
        }
    }
}

impl Segment for HktauV1 {
    const ID: SegmentId = SegmentId::from_static("HKTAU");
    const VERSION: u16 = 1;
    const ROLE: Role = Role::Request;

    fn decode(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        check_head::<Self>(raw)?;
        let reader = &mut Reader::new(*raw, cx, Self::ROLE);
        reader.field("class");
        let class = Slot::take(reader, UNBOUNDED, true)?;
        reader.field("card_number");
        let card_number = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("card_sequence");
        let card_sequence = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("list_number");
        let list_number = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("atc");
        let atc = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("tan");
        let tan = read_tan(reader)?;
        reader.finish()?;
        let value = Self { class, card_number, card_sequence, list_number, atc, tan };
        value.rules().map_err(Violation::to_segment_error)?;
        Ok(value)
    }

    fn encode(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        self.rules().map_err(Violation::to_encode_error)?;
        writer.field("class");
        Slot::write(&self.class, writer, UNBOUNDED, true)?;
        writer.field("card_number");
        Slot::write(&self.card_number, writer, UNBOUNDED, false)?;
        writer.field("card_sequence");
        Slot::write(&self.card_sequence, writer, UNBOUNDED, false)?;
        writer.field("list_number");
        Slot::write(&self.list_number, writer, UNBOUNDED, false)?;
        writer.field("atc");
        Slot::write(&self.atc, writer, UNBOUNDED, false)?;
        writer.field("tan");
        write_tan(self.tan.as_ref(), writer)
    }
}

impl HktauV1 {
    /// The rules of the table that depend on the medium alone [PINTAN
    /// E.2.2.1 a)]: `G` or `L`; the card's elements for `G` only, the card
    /// number mandatory for it; the list number for `L` only. The rules
    /// that depend on the BPD are the operation's.
    fn rules(&self) -> Result<(), Violation> {
        let generator = match self.class {
            TanMediumClass::Generator => true,
            TanMediumClass::List => false,
            _ => return Err(Violation::invalid("class")),
        };
        if generator && self.card_number.is_none() {
            return Err(Violation::missing("card_number"));
        }
        let card = [
            ("card_number", self.card_number.is_some()),
            ("card_sequence", self.card_sequence.is_some()),
            ("atc", self.atc.is_some()),
            ("tan", self.tan.is_some()),
        ];
        match card.into_iter().find(|(_, present)| *present && !generator) {
            Some((field, _)) => Err(Violation::not_allowed(field)),
            None if generator && self.list_number.is_some() => Err(Violation::not_allowed("list_number")),
            None => Ok(()),
        }
    }
}

crate::group! {
    /// Parameter TAN-Generator an- bzw. ummelden, DEG version 1 (PINTAN D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct ActivationParametersV1 {
        /// Eingabe TAN-Listennummer J/N (`jn`, M).
        list_number_input: bool [M],
        /// Eingabe Kartenfolgenummer J/N (`jn`, M).
        card_sequence_input: bool [M],
        /// Eingabe von ATC und TAN erforderlich (`jn`, M).
        atc_and_tan_required: bool [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Generator an- bzw. ummelden Parameter, version 1: PINTAN E.2.2.1
    /// c (see the module documentation for its elements).
    HitausV1: "HITAUS" version 1, ActivationParametersV1
}

crate::segment! {
    /// Mobilfunkverbindung freischalten, version 1: PINTAN E.2.3.2.1 a.
    /// Without a medium class; the code is at most eight characters.
    pub struct HkmtfV1: "HKMTF" version 1, Request {
        /// Bezeichnung des TAN-Mediums (`an ..32`, M).
        name: TanMediumName [M],
        /// Freischaltcode (`an ..8`, M, element version 1).
        activation_code: SecretAn<8> [M secret],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Mobilfunkverbindung freischalten Parameter, version 1: PINTAN
    /// E.2.3.2.1 c. "Geschäftsvorfallspezifische Parameter existieren
    /// nicht."
    HimtfsV1: "HIMTFS" version 1
}

crate::segment! {
    /// TAN-Medium deaktivieren oder löschen, version 1: PINTAN E.2.3.4.1 a.
    /// The classes are `L`, `G` and `M` (no bilateral media).
    pub struct HktmlV1: "HKTML" version 1, Request, check = hktml_rules {
        /// TAN-Medium-Klasse (`code 1`, M): `L`, `G` or `M`.
        class: TanMediumClass [M],
        /// TAN-Listennummer (`an ..20`, C): M for class `L`, N otherwise.
        list_number: Option<An<20>> [C],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C): M for class `M`, N
        /// otherwise.
        name: Option<TanMediumName> [C],
        /// Deaktivieren/Löschen (`code 1`, M).
        removal: MediumRemoval [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// TAN-Medium deaktivieren oder löschen Parameter, version 1: PINTAN
    /// E.2.3.4.1 c.
    HitmlsV1: "HITMLS" version 1
}

/// [PINTAN E.2.3.4.1 a)] TAN-Medium-Klasse "L, G, M"; TAN-Listennummer "M:
/// TAN-Medium-Klasse = L, N: sonst"; Bezeichnung des TAN-Mediums "M:
/// TAN-Medium-Klasse = M, N: sonst".
fn hktml_rules(hktml: &HktmlV1, _: Direction) -> Result<(), Violation> {
    if !matches!(hktml.class, TanMediumClass::List | TanMediumClass::Generator | TanMediumClass::Mobile) {
        return Err(Violation::invalid("class"));
    }
    let list = hktml.class == TanMediumClass::List;
    let named = hktml.class == TanMediumClass::Mobile;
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
