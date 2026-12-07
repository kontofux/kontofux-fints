//! Verwalten und Sperren der Online-Banking-PIN (PINTAN C.1, C.2): PIN
//! ändern (HKPAE, HIPAES), PIN sperren (HKPSP, HIPSPS) and PIN-Sperre
//! aufheben (HKPSA, HIPSAS), each in version 1.
//!
//! None of them has a response segment: "Es werden keine Datensegmente
//! zurückgemeldet." The old PIN goes into the signature tail as always;
//! HKPAE carries the new one, so it is written by hand: the new PIN is a
//! [`Pin`], erased on drop and never printed, like the one in `HNSHA`.

use std::fmt;

use crate::types::{Pin, SegmentId};
use crate::v3::segment::field::Reader;
use crate::v3::segment::{DecodeCx, EncodeError, Role, Segment, SegmentError, SegmentWriter};
use crate::v3::wire::RawSegment;

/// The longest PIN (`an ..99`, PINTAN C.1.1 a).
const PIN_MAX: usize = 99;

/// PIN ändern, version 1: PINTAN C.1.1 a.
///
/// Written by hand rather than with [`segment!`](crate::segment): the new
/// PIN is a secret, neither cloned nor compared.
pub struct HkpaeV1 {
    /// PIN (`an ..99`, O): "Es ist die neue PIN anzugeben."
    pub pin: Option<Pin>,
}

impl fmt::Debug for HkpaeV1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HkpaeV1").field("pin", &self.pin.as_ref().map(|_| "<secret>")).finish()
    }
}

#[cfg(test)]
impl crate::v3::segment::canary::Canary for HkpaeV1 {
    fn canary() -> Self {
        Self { pin: Some(Pin::new("\u{a7}".repeat(5))) }
    }
}

impl Segment for HkpaeV1 {
    const ID: SegmentId = SegmentId::from_static("HKPAE");
    const VERSION: u16 = 1;
    const ROLE: Role = Role::Request;

    fn decode(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        if raw.head().id != Self::ID || raw.head().version != Self::VERSION {
            return Err(SegmentError::WrongSegment);
        }
        let reader = &mut Reader::new(*raw, cx, Self::ROLE);
        reader.field("pin");
        // Straight into a `Pin`: the text is not copied on the way.
        let pin = reader.secret_text(PIN_MAX)?.map(Pin::new);
        reader.finish()?;
        Ok(Self { pin })
    }

    fn encode(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.field("pin");
        match &self.pin {
            Some(pin) => writer.secret_text(pin.expose(), PIN_MAX),
            None => writer.skip(),
        }
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// PIN ändern Parameter, version 1: PINTAN C.1.1 c.
    /// "Geschäftsvorfallspezifische Parameter existieren nicht."
    HipaesV1: "HIPAES" version 1
}

crate::segment! {
    /// PIN sperren, version 1: PINTAN C.2.2 a. Only the segment head; "Der
    /// Signaturabschluss muss eine gültige PIN enthalten."
    pub struct HkpspV1: "HKPSP" version 1, Request {}
}

crate::v3::segment::parameters::parameter_segment! {
    /// PIN sperren Parameter, version 1: PINTAN C.2.2 c.
    HipspsV1: "HIPSPS" version 1
}

crate::segment! {
    /// PIN-Sperre aufheben, version 1: PINTAN C.2.3 a. Only the segment
    /// head; PIN and TAN are in the signature tail.
    pub struct HkpsaV1: "HKPSA" version 1, Request {}
}

crate::v3::segment::parameters::parameter_segment! {
    /// PIN-Sperre aufheben Parameter, version 1: PINTAN C.2.3 c.
    HipsasV1: "HIPSAS" version 1
}
