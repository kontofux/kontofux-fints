//! The user's credentials, borrowed per call. Public as
//! [`crate::sca::Credentials`] (docs/API.md §2.2).

use std::fmt;
use std::sync::Arc;

use super::SecurityMethod;
use crate::rah::SecurityMedium;
use crate::types::Pin;

/// What authenticates the user's messages: the secret, or the reference to
/// a key, of one security method.
///
/// Every engine and driver call that builds a message borrows the
/// credentials for the duration of that call; they are never stored in a
/// dialog, in the persisted state or in a continuation.
///
/// Opaque on purpose: PIN/TAN today ([`Credentials::pin`]), RAH-10 with a
/// software key under the feature `unstable-rah`; a key on an external
/// signing device (chip card) would be one more constructor, never a change
/// of the calls that take `&Credentials`.
///
/// ```
/// use kontofux_fints::sca::{Credentials, SecurityMethod};
/// use kontofux_fints::types::Pin;
///
/// let credentials = Credentials::pin(Pin::new("12345".to_owned()));
/// assert_eq!(credentials.method(), SecurityMethod::Pin);
/// assert!(!format!("{credentials:?}").contains("12345"));
/// ```
pub struct Credentials {
    secret: Secret,
}

/// The secret of one security method, for the mechanism selection and the
/// key flows inside the crate.
pub(crate) enum Secret {
    /// PIN/TAN: the user's PIN, erased when dropped and never printed.
    Pin(Pin),
    /// RAH-10: the user's unlocked security medium. Shared: the application
    /// keeps a handle to write the medium back when its revision changed.
    /// Only `unstable-rah` lets an application create it.
    #[cfg_attr(not(feature = "unstable-rah"), allow(dead_code))]
    Key(Arc<SecurityMedium>),
}

impl Credentials {
    /// Credentials for PIN/TAN: the user's PIN (or online-banking
    /// password).
    pub fn pin(pin: Pin) -> Self {
        Self { secret: Secret::Pin(pin) }
    }

    /// **Unstable:** not covered by semver (docs/API.md §2).
    ///
    /// Credentials for RAH-10 with the keys of `medium`. The application
    /// keeps its own handle to `medium` to write it back when its
    /// [revision](SecurityMedium::revision) changed.
    #[cfg(feature = "unstable-rah")]
    #[cfg_attr(docsrs, doc(cfg(feature = "unstable-rah")))]
    pub fn key(medium: Arc<SecurityMedium>) -> Self {
        Self { secret: Secret::Key(medium) }
    }

    /// **Unstable:** not covered by semver (docs/API.md §2).
    ///
    /// The security medium of RAH-10 credentials; `None` for PIN/TAN.
    #[cfg(feature = "unstable-rah")]
    #[cfg_attr(docsrs, doc(cfg(feature = "unstable-rah")))]
    pub fn medium(&self) -> Option<&Arc<SecurityMedium>> {
        match &self.secret {
            Secret::Key(medium) => Some(medium),
            Secret::Pin(_) => None,
        }
    }

    /// The security method the credentials belong to.
    pub fn method(&self) -> SecurityMethod {
        match self.secret {
            Secret::Pin(_) => SecurityMethod::Pin,
            Secret::Key(_) => SecurityMethod::Rah,
        }
    }

    /// The medium of RAH-10 credentials, for the key flows; `None` for
    /// PIN/TAN.
    pub(crate) fn rah_medium(&self) -> Option<&SecurityMedium> {
        match &self.secret {
            Secret::Key(medium) => Some(medium),
            Secret::Pin(_) => None,
        }
    }

    /// The secret, for the crate's mechanism selection.
    pub(crate) fn secret(&self) -> &Secret {
        &self.secret
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.secret {
            Secret::Pin(pin) => f.debug_tuple("Pin").field(pin).finish(),
            Secret::Key(medium) => f.debug_tuple("Key").field(medium).finish(),
        }
    }
}

impl From<Pin> for Credentials {
    fn from(pin: Pin) -> Self {
        Self::pin(pin)
    }
}

#[cfg(feature = "unstable-rah")]
impl From<Arc<SecurityMedium>> for Credentials {
    fn from(medium: Arc<SecurityMedium>) -> Self {
        Self::key(medium)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_name_their_method_and_hide_the_secret() {
        let credentials = Credentials::from(Pin::new("12345".to_owned()));
        assert_eq!(credentials.method(), SecurityMethod::Pin);
        assert_eq!(format!("{credentials:?}"), "Pin(Pin(***))");
    }
}
