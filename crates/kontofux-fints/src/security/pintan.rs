//! The PIN/TAN mechanism: the envelope of PINTAN B.9 around the order
//! segments, with PIN and TAN in the signature tail (see the module
//! documentation of [`crate::security`] for the values it writes).

use std::fmt;

use super::heads::{self, code, invalid};
use super::{
    Body, Mechanism, Opened, SealMeta, SealedBody, SecurityError, SecurityMethod, SecurityProfile, control_reference,
};
use crate::compat::{Conformance, Deviations};
use crate::env::Env;
use crate::sealed;
use crate::types::{Pin, Tan, TanMethodId, Timestamp};
use crate::v3::message::{Frame, MessageBuilder, MessageHeader};
use crate::v3::segment::element::{An, Bin, Num};
use crate::v3::segment::security::{
    Compression, EncryptionAlgorithm, HashAlgorithm, HnshaV2, HnshkV4, HnvsdV1, HnvskV3, KeyKind, KeyName, Profile,
    SecurityArea, SecurityFunction, SecurityIdentification, SecurityMethodCode, SecurityRole, SecurityTimestamp,
    SignatureAlgorithm, UserSignature,
};
use crate::v3::segment::{DecodeCx, Segment};
use crate::v3::wire::{RawMessage, RawValue};

/// PIN/TAN (PINTAN): the PIN authenticates every message, a TAN or an
/// approval on another device authorises an order.
///
/// Borrows its secrets for the duration of one message.
pub struct PinTan<'a> {
    pin: &'a Pin,
    tan: Option<&'a Tan>,
    method: TanMethodId,
}

impl fmt::Debug for PinTan<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PinTan").field("method", &self.method).field("tan", &self.tan.is_some()).finish()
    }
}

impl<'a> PinTan<'a> {
    /// PIN/TAN with the TAN method chosen for the dialog.
    pub fn new(pin: &'a Pin, method: TanMethodId) -> Self {
        Self { pin, tan: None, method }
    }

    /// Adds the TAN that authorises the order in this message.
    pub fn with_tan(mut self, tan: &'a Tan) -> Self {
        self.tan = Some(tan);
        self
    }

    /// The TAN method of the dialog.
    pub fn method(&self) -> TanMethodId {
        self.method
    }

    fn version(&self) -> u8 {
        if self.method.is_two_step() { 2 } else { 1 }
    }
}

impl sealed::Sealed for PinTan<'_> {}

impl Mechanism for PinTan<'_> {
    /// `PIN:1` in a one-step dialog, `PIN:2` in a two-step dialog (PINTAN B.9).
    fn profile(&self) -> SecurityProfile {
        SecurityProfile { method: SecurityMethod::Pin, version: self.version() }
    }

    /// Writes the message: `HNHBK`, `HNVSK`, `HNVSD` with `HNSHK`, the body
    /// and `HNSHA`, then `HNHBS` (PINTAN B.9). Draws four bytes of entropy
    /// for the control reference and nothing else.
    fn seal(&mut self, body: &Body<'_>, meta: &SealMeta, env: &mut Env<'_>) -> Result<SealedBody, SecurityError> {
        let reference = control_reference(env)?;
        let envelope = Envelope { meta, now: env.now, version: self.version() };
        let header = MessageHeader {
            protocol: meta.protocol,
            dialog_id: meta.dialog.clone(),
            number: meta.message_number,
            reference: None,
        };
        let mut message = MessageBuilder::encrypted(header, envelope.encryption_head()?);
        message.push(&envelope.signature_head(self.method, &reference)?, None)?;
        message.push_encoded(body.as_bytes(), body.count())?;
        let tail = HnshaV2 {
            control_reference: reference,
            validation: None,
            user_signature: Some(UserSignature {
                pin: Pin::new(self.pin.expose().to_owned()),
                tan: self.tan.map(|tan| Tan::new(tan.expose().to_owned())),
            }),
        };
        message.push(&tail, None)?;
        Ok(SealedBody::new(message.finish()?))
    }

    /// Checks the envelope of a bank message (`HNVSK` with the PIN/TAN
    /// profile, then `HNVSD`, Formals B.8) and returns its content.
    fn open<'a>(&mut self, message: &Frame<'a>) -> Result<Opened<'a>, SecurityError> {
        Self::open_envelope(message)
    }
}

impl PinTan<'_> {
    /// [`Mechanism::open`] for PIN/TAN, which needs no secret: the envelope
    /// (`HNVSK` with the PIN/TAN profile, then `HNVSD`, Formals B.8; PINTAN
    /// B.9) holds the segments in clear text, protected by TLS only. For a
    /// message of either side, so a test bank can read customer messages
    /// with it.
    pub fn open_envelope<'a>(message: &Frame<'a>) -> Result<Opened<'a>, SecurityError> {
        open_envelope(message.outer())
    }
}

/// The content of a PIN/TAN envelope.
fn open_envelope<'a>(message: &RawMessage<'a>) -> Result<Opened<'a>, SecurityError> {
    let head = message.segment(1).filter(|segment| segment.head().id == HnvskV3::ID);
    let data = message.segment(2).filter(|segment| segment.head().id == HnvsdV1::ID);
    let (Some(head), Some(data)) = (head, data) else { return Err(SecurityError::InvalidEnvelope) };
    let mut deviations = Deviations::new();
    let head = HnvskV3::decode(&head, &mut DecodeCx::new(Conformance::Tolerant, &mut deviations))
        .map_err(|_| SecurityError::InvalidEnvelope)?;
    if head.profile.method != SecurityMethodCode::Pin {
        return Err(SecurityError::InvalidEnvelope);
    }
    match data.de(2) {
        Some(RawValue::Binary(segments)) => Ok(Opened::borrowed(segments)),
        _ => Err(SecurityError::InvalidEnvelope),
    }
}

/// The values every envelope segment shares (PINTAN B.9.2 to B.9.9).
struct Envelope<'m> {
    meta: &'m SealMeta,
    now: Timestamp,
    version: u8,
}

impl Envelope<'_> {
    fn profile(&self) -> Result<Profile, SecurityError> {
        heads::profile(SecurityMethodCode::Pin, self.version)
    }

    fn identification(&self) -> Result<SecurityIdentification, SecurityError> {
        heads::identification(self.meta.system_id.as_ref())
    }

    fn timestamp(&self) -> SecurityTimestamp {
        heads::timestamp(self.now)
    }

    /// `<country>:<bank code>:<user>:<kind>:0:0` (PINTAN B.9.2).
    fn key(&self, kind: KeyKind) -> Result<KeyName, SecurityError> {
        heads::key_name(&self.meta.bank, self.meta.user.clone(), kind, 0, 0)
    }

    /// `HNVSK`: clear text under TLS, encryption function 998, the filler
    /// key of PINTAN B.9.9.
    fn encryption_head(&self) -> Result<HnvskV3, SecurityError> {
        let key = Bin::new(vec![0; 8]).map_err(|_| invalid("encryption"))?;
        Ok(HnvskV3 {
            profile: self.profile()?,
            function: SecurityFunction::Cleartext,
            role: SecurityRole::Issuer,
            identification: self.identification()?,
            timestamp: self.timestamp(),
            encryption: EncryptionAlgorithm {
                usage: code(2),
                mode: code(2),
                algorithm: code(13),
                key,
                key_kind: code(5),
                iv_kind: code(1),
                iv: None,
            },
            key: self.key(KeyKind::Encryption)?,
            compression: Compression::None,
            certificate: None,
        })
    }

    /// `HNSHK` with the method as security function (PINTAN B.9.1, B.9.4 to
    /// B.9.6) and the filler signature id `1` (PINTAN B.7).
    fn signature_head(&self, method: TanMethodId, reference: &An<14>) -> Result<HnshkV4, SecurityError> {
        Ok(HnshkV4 {
            profile: self.profile()?,
            function: SecurityFunction::PinTan(method),
            control_reference: reference.clone(),
            area: SecurityArea::HeadAndData,
            role: SecurityRole::Issuer,
            identification: self.identification()?,
            reference_number: Num::new(1).map_err(|_| invalid("reference_number"))?,
            timestamp: self.timestamp(),
            hash: HashAlgorithm { usage: code(1), algorithm: code(999), parameter_kind: code(1), parameter: None },
            signature: SignatureAlgorithm { usage: code(6), algorithm: code(10), mode: code(16) },
            key: self.key(KeyKind::Signing)?,
            certificate: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::testing::Failing;
    use crate::types::{BankCode, DialogId, UserId};

    #[test]
    fn pin_tan_announces_its_profile() {
        let pin = Pin::new("12345".to_owned());
        let one_step = PinTan::new(&pin, TanMethodId::ONE_STEP);
        assert_eq!(one_step.profile().to_string(), "PIN:1");
        let tan = Tan::new("123456".to_owned());
        let two_step = PinTan::new(&pin, TanMethodId::new(912).unwrap()).with_tan(&tan);
        assert_eq!(two_step.profile().to_string(), "PIN:2");
        assert_eq!(two_step.method().get(), 912);
        // Neither secret is printed.
        assert!(!format!("{two_step:?}").contains("12345"));
    }

    #[test]
    fn sealing_fails_without_entropy_and_writes_nothing() {
        let pin = Pin::new("12345".to_owned());
        let meta = SealMeta {
            protocol: 300,
            dialog: DialogId::new("0").unwrap(),
            message_number: 1,
            bank: BankCode::germany("12345678").unwrap(),
            user: UserId::new("testuser").unwrap(),
            system_id: None,
            sealing: crate::security::Sealing::Signed,
        };
        let mut entropy = Failing;
        let mut env = Env::new(Timestamp::EPOCH, &mut entropy);
        let error = PinTan::new(&pin, TanMethodId::ONE_STEP).seal(&Body::new(b"", 0), &meta, &mut env).unwrap_err();
        assert!(matches!(error, SecurityError::Entropy(_)), "{error}");
        assert!(!format!("{meta:?}").contains("testuser"));
    }
}
