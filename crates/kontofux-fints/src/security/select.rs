//! The one place where credentials choose their security mechanism, for
//! sealing customer messages and for opening the bank's answers alike
//! (docs/ARCHITECTURE.md §6).
//!
//! Each mechanism is a module (`pintan`, `rah`), a variant of
//! [`crate::security::Credentials`] and an arm here; nothing above layer (c)
//! names one.

use super::{
    Body, ClearText, Credentials, Mechanism, Opened, PinTan, SealMeta, SealedBody, Secret, SecurityError,
    SecurityProfile,
};
use crate::env::Env;
use crate::limits::Limits;
use crate::rah::Rah;
use crate::sealed;
use crate::types::{Tan, TanMethodId};
use crate::v3::message::Frame;

/// The mechanism the credentials of a dialog select.
#[derive(Debug)]
pub(crate) enum Selected<'a> {
    PinTan(PinTan<'a>),
    Rah(Rah<'a>),
}

/// The mechanism of `credentials` for a dialog with the two-step `method`
/// (or the one-step method `999`). RAH-10 has no TAN method and ignores it.
pub(crate) fn select(credentials: &Credentials, method: TanMethodId) -> Selected<'_> {
    match credentials.secret() {
        Secret::Pin(pin) => Selected::PinTan(PinTan::new(pin, method)),
        Secret::Key(medium) => Selected::Rah(Rah::new(medium)),
    }
}

impl<'a> Selected<'a> {
    /// Adds the TAN that authorises the order in the message. Only PIN/TAN
    /// carries one; another mechanism ignores it.
    #[must_use]
    pub(crate) fn with_tan(self, tan: Option<&'a Tan>) -> Self {
        match (self, tan) {
            (Self::PinTan(mechanism), Some(tan)) => Self::PinTan(mechanism.with_tan(tan)),
            (selected, _) => selected,
        }
    }
}

impl Selected<'_> {
    /// The same mechanism reading the content of bank messages within
    /// `limits`, those of the access.
    #[must_use]
    pub(crate) fn within(self, limits: &Limits) -> Self {
        match self {
            Self::Rah(mechanism) => Self::Rah(mechanism.within(limits)),
            selected => selected,
        }
    }

    /// How far a bank message without envelope can be trusted (Formals
    /// B.7.6, C.1.3): PIN/TAN reads it as it is, a key mechanism checks its
    /// signature.
    pub(crate) fn open_clear(&self, message: &Frame<'_>) -> Result<ClearText, SecurityError> {
        match self {
            Self::PinTan(_) => Ok(ClearText::Plain),
            Self::Rah(mechanism) => mechanism.open_clear(message),
        }
    }
}

impl sealed::Sealed for Selected<'_> {}

impl Mechanism for Selected<'_> {
    fn profile(&self) -> SecurityProfile {
        match self {
            Self::PinTan(mechanism) => mechanism.profile(),
            Self::Rah(mechanism) => mechanism.profile(),
        }
    }

    fn seal(&mut self, body: &Body<'_>, meta: &SealMeta, env: &mut Env<'_>) -> Result<SealedBody, SecurityError> {
        match self {
            Self::PinTan(mechanism) => mechanism.seal(body, meta, env),
            Self::Rah(mechanism) => mechanism.seal(body, meta, env),
        }
    }

    fn open<'m>(&mut self, message: &Frame<'m>) -> Result<Opened<'m>, SecurityError> {
        match self {
            Self::PinTan(mechanism) => mechanism.open(message),
            Self::Rah(mechanism) => mechanism.open(message),
        }
    }
}

/// Opens the envelope of an answer in a dialog without credentials (an
/// anonymous dialog, Formals C.5): its messages are neither signed nor
/// encrypted, so only an envelope that needs no key, PIN/TAN's clear text,
/// is accepted.
pub(crate) fn open_unkeyed<'m>(message: &Frame<'m>) -> Result<Opened<'m>, SecurityError> {
    PinTan::open_envelope(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::{Conformance, Deviations};
    use crate::limits::Limits;
    use crate::types::Pin;
    use crate::v3::message;

    const ANSWER: &[u8] =
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors/dialogs/sync/02-end.response.fints"));

    fn credentials() -> Credentials {
        Credentials::from(Pin::new("12345".to_owned()))
    }

    #[test]
    fn a_pin_selects_pin_tan_for_sealing_and_opening() {
        // [PINTAN B.9.1] PIN:1 for the one-step method, PIN:2 for a two-step one.
        let credentials = credentials();
        assert_eq!(select(&credentials, TanMethodId::ONE_STEP).profile().to_string(), "PIN:1");
        let two_step = TanMethodId::new(912).unwrap();
        assert_eq!(select(&credentials, two_step).profile().to_string(), "PIN:2");

        let mut deviations = Deviations::new();
        let frame = message::read_with(ANSWER, &Limits::default(), Conformance::Strict, &mut deviations).unwrap();
        let opened = select(&credentials, two_step).open(&frame).unwrap();
        assert!(opened.as_bytes().starts_with(b"HIRMG:2:2"));
    }

    #[test]
    fn an_envelope_of_another_security_method_is_refused() {
        // [Formals B.8; HBCI B.5] an RAH envelope is not PIN/TAN's to open,
        // with credentials or without.
        let mut answer = ANSWER.to_vec();
        let at = answer.windows(17).position(|window| window == b"HNVSK:998:3+PIN:1").unwrap();
        answer.splice(at + 12..at + 17, *b"RAH:9");
        let mut deviations = Deviations::new();
        let frame = message::read_with(&answer, &Limits::default(), Conformance::Tolerant, &mut deviations).unwrap();
        let credentials = credentials();
        let selected = select(&credentials, TanMethodId::ONE_STEP).open(&frame);
        assert!(matches!(selected, Err(SecurityError::InvalidEnvelope)), "{selected:?}");
        assert!(matches!(open_unkeyed(&frame), Err(SecurityError::InvalidEnvelope)));
    }
}
