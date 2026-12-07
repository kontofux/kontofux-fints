//! The security envelope: Signaturkopf, Signaturabschluss,
//! Verschlüsselungskopf and Verschlüsselte Daten (HBCI B.5), with the
//! data element groups of the HBCI data dictionary.
//!
//! PIN/TAN uses the same segments with fixed filler values where HBCI
//! carries keys and algorithms (PINTAN B.9); which values the engine writes
//! is documented in [`crate::security`]. Elements that HBCI restricts to a
//! list but PIN/TAN fills with other values are kept open
//! ([`AlgorithmCode`]).

mod groups;
mod keys;

use std::fmt;

use super::element::{An, Bin, Bytes, Num};
use super::field::{Field, Reader, Slot, UNBOUNDED};
use super::{DecodeCx, EncodeError, Role, Segment, SegmentError, SegmentWriter};
use crate::types::{Pin, SegmentId, Tan};
use crate::v3::wire::RawSegment;

pub use self::groups::{
    AlgorithmCode, Certificate, CertificateKind, Compression, EncryptionAlgorithm, HashAlgorithm, KeyKind, KeyName,
    Profile, SecurityArea, SecurityFunction, SecurityIdentification, SecurityMethodCode, SecurityParty, SecurityRole,
    SecurityTimestamp, SignatureAlgorithm, TimestampKind,
};
pub use self::keys::{
    HiisaV3, HisspV3, HkisaV3, HksakV3, HksspV3, KeyFunction, KeyMessageRelation, PublicKeyGroup, PublicKeyUsage,
    RevocationReason,
};

crate::segment! {
    /// Signaturkopf, HBCI B.5.1 (PIN/TAN: PINTAN B.9.1 to B.9.6).
    pub struct HnshkV4: "HNSHK" version 4, Admin {
        /// Sicherheitsprofil (M).
        profile: Profile [M],
        /// Sicherheitsfunktion, kodiert (`code ..3`, M).
        function: SecurityFunction [M],
        /// Sicherheitskontrollreferenz (`an ..14`, M, <> 0): links head and tail.
        control_reference: An<14> [M],
        /// Bereich der Sicherheitsapplikation, kodiert (`code ..3`, M).
        area: SecurityArea [M],
        /// Rolle des Sicherheitslieferanten, kodiert (`code ..3`, M).
        role: SecurityRole [M],
        /// Sicherheitsidentifikation, Details (M).
        identification: SecurityIdentification [M personal],
        /// Sicherheitsreferenznummer (`num ..16`, M): the signature id.
        reference_number: Num<16> [M],
        /// Sicherheitsdatum und -uhrzeit (M).
        timestamp: SecurityTimestamp [M],
        /// Hashalgorithmus (M).
        hash: HashAlgorithm [M],
        /// Signaturalgorithmus (M).
        signature: SignatureAlgorithm [M],
        /// Schlüsselname (M).
        key: KeyName [M personal],
        /// Zertifikat (C; PIN/TAN: N).
        certificate: Option<Certificate> [C],
    }
}

/// Benutzerdefinierte Signatur (PINTAN D, version 1): PIN and, where a
/// transaction needs one, TAN.
///
/// Secret: not `Clone`, not comparable, and `Debug` prints neither value.
pub struct UserSignature {
    /// PIN (`an ..99`, M).
    pub pin: Pin,
    /// TAN (`an ..99`, O). With process variant 2 a TAN is only sent in
    /// HKTAN's message; PINTAN B.9.7.
    pub tan: Option<Tan>,
}

impl fmt::Debug for UserSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UserSignature")
            .field("pin", &"<secret>")
            .field("tan", &self.tan.as_ref().map(|_| "<secret>"))
            .finish()
    }
}

/// Signaturabschluss, HBCI B.5.2 (PIN/TAN: PINTAN B.9.7).
///
/// Written by hand rather than with [`segment!`](crate::segment): the user
/// signature holds secrets, which are neither cloned nor compared.
#[derive(Debug)]
pub struct HnshaV2 {
    /// Sicherheitskontrollreferenz (`an ..14`, M): as in the signature head.
    pub control_reference: An<14>,
    /// Validierungsresultat (`bin ..512`, C: M for HBCI, N for PIN/TAN).
    pub validation: Option<Bin<512>>,
    /// Benutzerdefinierte Signatur (C: N for HBCI; PIN/TAN: M in customer
    /// messages, N in bank messages, PINTAN B.7).
    pub user_signature: Option<UserSignature>,
}

/// The longest PIN or TAN (`an ..99`, PINTAN D "Benutzerdefinierte
/// Signatur").
const SECRET_MAX: usize = 99;

impl Field for UserSignature {
    fn read(reader: &mut Reader<'_, '_>) -> Result<Option<Self>, SegmentError> {
        reader.group(|reader| {
            let pin = reader.secret_text(SECRET_MAX)?.map(Pin::new);
            let tan = reader.secret_text(SECRET_MAX)?.map(Tan::new);
            match (pin, tan) {
                (Some(pin), tan) => Ok(Some(Self { pin, tan })),
                (None, None) => Ok(None),
                (None, Some(_)) => Err(reader.missing()),
            }
        })
    }

    fn write(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.group(|writer| {
            writer.secret_text(self.pin.expose(), SECRET_MAX)?;
            match &self.tan {
                Some(tan) => writer.secret_text(tan.expose(), SECRET_MAX),
                None => writer.skip(),
            }
        })
    }

    fn skip(writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.group(|writer| {
            writer.skip()?;
            writer.skip()
        })
    }

    fn width() -> Option<u16> {
        Some(2)
    }
}

#[cfg(test)]
impl super::canary::Canary for HnshaV2 {
    fn canary() -> Self {
        use super::canary::Canary;
        let user_signature =
            UserSignature { pin: Pin::new("\u{a7}".repeat(5)), tan: Some(Tan::new("\u{a7}".repeat(6))) };
        Self { control_reference: An::canary(), validation: Canary::canary(), user_signature: Some(user_signature) }
    }
}

impl Segment for HnshaV2 {
    const ID: SegmentId = SegmentId::from_static("HNSHA");
    const VERSION: u16 = 2;
    const ROLE: Role = Role::Admin;

    fn decode(raw: &RawSegment<'_, '_>, cx: &mut DecodeCx<'_>) -> Result<Self, SegmentError> {
        if raw.head().id != Self::ID || raw.head().version != Self::VERSION {
            return Err(SegmentError::WrongSegment);
        }
        let reader = &mut Reader::new(*raw, cx, Self::ROLE);
        reader.field("control_reference");
        let control_reference = Slot::take(reader, UNBOUNDED, true)?;
        reader.field("validation");
        let validation = Slot::take(reader, UNBOUNDED, false)?;
        reader.field("user_signature");
        let user_signature = Slot::take(reader, UNBOUNDED, false)?;
        reader.finish()?;
        Ok(Self { control_reference, validation, user_signature })
    }

    fn encode(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.field("control_reference");
        Slot::write(&self.control_reference, writer, UNBOUNDED, true)?;
        writer.field("validation");
        Slot::write(&self.validation, writer, UNBOUNDED, false)?;
        writer.field("user_signature");
        Slot::write(&self.user_signature, writer, UNBOUNDED, false)
    }
}

crate::segment! {
    /// Verschlüsselungskopf, HBCI B.5.3 (PIN/TAN: PINTAN B.9.8): segment
    /// number 998 (Formals B.8).
    pub struct HnvskV3: "HNVSK" version 3, Admin {
        /// Sicherheitsprofil (M).
        profile: Profile [M],
        /// Sicherheitsfunktion, kodiert (`code ..3`, M): `998` with PIN/TAN.
        function: SecurityFunction [M],
        /// Rolle des Sicherheitslieferanten, kodiert (`code ..3`, M).
        role: SecurityRole [M],
        /// Sicherheitsidentifikation, Details (M).
        identification: SecurityIdentification [M personal],
        /// Sicherheitsdatum und -uhrzeit (M).
        timestamp: SecurityTimestamp [M],
        /// Verschlüsselungsalgorithmus (M).
        encryption: EncryptionAlgorithm [M],
        /// Schlüsselname (M).
        key: KeyName [M personal],
        /// Komprimierungsfunktion (`code ..3`, M).
        compression: Compression [M],
        /// Zertifikat (C; PIN/TAN: N).
        certificate: Option<Certificate> [C],
    }
}

crate::segment! {
    /// Verschlüsselte Daten, HBCI B.5.4: segment number 999 (Formals B.8).
    /// With PIN/TAN the data are the signed segments in clear text (PINTAN
    /// B.9.10), including the PIN.
    pub struct HnvsdV1: "HNVSD" version 1, Admin {
        /// Daten, verschlüsselt (`bin ..`, M).
        data: Bytes [M secret],
    }
}
