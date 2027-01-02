//! Long-lived state: everything the library learns about one access and
//! needs again.
//!
//! [`AccessState`] is one explicit value owned by the application. The
//! library never reads or writes a file: a driver holds the state while it
//! works, the application reads it back, compares [`AccessState::revision`]
//! with what it last stored and persists [`AccessState::to_bytes`] however it
//! likes.
//!
//! # Stability contract (docs/ARCHITECTURE.md §11)
//!
//! 1. The encoding is the library's own, versioned format.
//! 2. Bank and user parameter data are stored as the original segment bytes
//!    and parsed again on load, so a newer library understands segments an
//!    older one could only preserve.
//! 3. A released format version is frozen. Every release reads every format
//!    written by an earlier release of the same major version.
//! 4. State written by a newer release is read if its format version is
//!    known (unknown sections are kept); otherwise loading fails with
//!    [`StateError::TooNew`], never with a silent partial load.
//! 5. The state is a cache plus the system id: losing it is recoverable by
//!    synchronising again.
//! 6. It holds no secrets (no PIN, no TAN, no keys). It does hold personal
//!    data: the application encrypts it at rest.
//! 7. It records the access it belongs to ([`AccessState::access`]): a
//!    driver binds a state to its setup when the access is built, the engine
//!    when the first answer of the bank changes it. Used with a setup for
//!    another access, it is refused with
//!    [`Error::WrongAccess`](crate::Error::WrongAccess) before any I/O.
//!
//! A driver with a store persists the state by itself, as part of the
//! record of the access ([`crate::store`]).
//!
mod age;
mod bank;
mod capabilities;
mod learn;
mod limit;
mod methods;
mod offers;
mod presentation;
mod schemas;
mod stored;
mod user;

use std::fmt;

use crate::compat::ObservedBehaviour;
use crate::limits::LimitExceeded;
use crate::persist::Section;
use crate::setup::AccessId;
use crate::types::{Date, Protocol, SystemId, TanMediumName, TanMethodId};

pub use self::age::ParametersAge;
pub use self::bank::BankParameters;
pub(crate) use self::bank::{bank_code, is_bpd_segment};
pub use self::capabilities::{Availability, Capabilities, Service, StatementFormat, TanNeed};
pub(crate) use self::learn::{Changes, Learned};
pub use self::limit::{AccountLimit, AccountLimitKind};
pub(crate) use self::methods::MethodParameters;
pub use self::methods::TanMethod;
pub use self::offers::{DebitReturns, PinLength, StandingOrderChanges, StandingOrderDeletion, TrustedPayeeChanges};
pub use self::presentation::TanPresentation;
pub use self::schemas::SepaOrder;
pub(crate) use self::schemas::accepted as accepted_schemas;
pub(crate) use self::user::is_upd_segment;
pub use self::user::{Account, Permission, UserParameters};

/// Why persisted bytes could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StateError {
    /// The bytes are not a value persisted by this library.
    NotRecognised,
    /// The bytes are a persisted value of another kind, for example a state
    /// where a challenge was expected, or a challenge of another operation.
    WrongKind,
    /// The bytes were written by a newer release in a format this one does
    /// not know. Nothing was loaded.
    TooNew {
        /// The format version found.
        found: u16,
        /// The newest format version this release reads.
        supported: u16,
    },
    /// The bytes end early or a length field points beyond their end.
    Truncated,
    /// The value is damaged outside the content of its sections: a section
    /// repeated, a framing or a checksum that does not hold.
    Corrupt,
    /// A section this release knows has invalid content.
    CorruptSection {
        /// The section, for example `"bank parameters"`.
        section: &'static str,
    },
    /// The bytes are larger than any value this library writes.
    Limit(LimitExceeded),
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRecognised => f.write_str("not a value persisted by this library"),
            Self::WrongKind => f.write_str("a persisted value of another kind"),
            Self::TooNew { found, supported } => {
                write!(f, "written in format {found}, but this release reads formats up to {supported}")
            }
            Self::Truncated => f.write_str("the persisted value is truncated"),
            Self::Corrupt => f.write_str("the persisted value is corrupt"),
            Self::CorruptSection { section } => {
                write!(f, "the section \"{section}\" of the persisted value is corrupt")
            }
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl std::error::Error for StateError {}

impl StateError {
    /// Names the section a content error was found in.
    pub(crate) fn in_section(self, section: &'static str) -> Self {
        match self {
            Self::Corrupt => Self::CorruptSection { section },
            other => other,
        }
    }
}

/// Why a choice could not be recorded in the state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetupError {
    /// The TAN method is not among those the bank allows for this user.
    /// Synchronise first, then choose from [`AccessState::tan_methods`].
    UnknownTanMethod(TanMethodId),
    /// A TAN medium was chosen before a TAN method.
    NoTanMethod,
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTanMethod(id) => write!(f, "TAN method {id} is not allowed for this user"),
            Self::NoTanMethod => f.write_str("choose a TAN method before a TAN medium"),
        }
    }
}

impl std::error::Error for SetupError {}

/// Everything the library knows about one access (one user at one bank).
///
/// See the module documentation for ownership and the stability contract.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccessState {
    revision: u64,
    access: Option<AccessId>,
    bank: Option<BankParameters>,
    user: Option<UserParameters>,
    system_id: Option<SystemId>,
    protocol: Option<Protocol>,
    /// The security functions of the last return code 3920, the one-step
    /// function included; empty while the bank never sent one.
    allowed: Vec<TanMethodId>,
    /// The allowed methods the bank parameter data describe: derived from
    /// `allowed` and `bank`.
    tan_methods: Vec<TanMethod>,
    parameters_age: ParametersAge,
    tan_method: Option<TanMethodId>,
    tan_medium: Option<TanMediumName>,
    observed: ObservedBehaviour,
    /// Sections of a newer release, kept so that they survive a round trip.
    preserved: Vec<Section>,
}

impl AccessState {
    /// The state of an access that was never used.
    pub fn new() -> Self {
        Self::default()
    }

    /// A counter that grows with every change. Compare it with the value at
    /// the last save to know whether the state must be persisted again. It
    /// starts at zero for every loaded state and is not itself persisted.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The bank parameter data, once received.
    pub fn bank(&self) -> Option<&BankParameters> {
        self.bank.as_ref()
    }

    /// The user parameter data, once received.
    pub fn user(&self) -> Option<&UserParameters> {
        self.user.as_ref()
    }

    /// The system id the bank assigned to this installation, once
    /// synchronised.
    pub fn system_id(&self) -> Option<&SystemId> {
        self.system_id.as_ref()
    }

    /// The protocol version negotiated with the bank.
    pub fn protocol(&self) -> Option<Protocol> {
        self.protocol
    }

    /// The two-step TAN methods the user can choose from: those the bank
    /// allows for the user (return code 3920, PINTAN B.8.2) and describes
    /// in its parameter data.
    ///
    /// While the bank never sent 3920 (some banks refuse the one-step
    /// dialog that would bring it), every two-step method
    /// the bank parameter data describe is listed, not confirmed
    /// ([`TanMethod::is_confirmed`]): the bank may still refuse the one
    /// chosen. Empty before any parameter data, and for a bank without
    /// strong customer authentication over FinTS ([`Self::uses_one_step`]).
    pub fn tan_methods(&self) -> &[TanMethod] {
        &self.tan_methods
    }

    /// The TAN method chosen for future dialogs.
    pub fn selected_tan_method(&self) -> Option<&TanMethod> {
        let selected = self.tan_method?;
        self.tan_methods.iter().find(|method| method.id == selected)
    }

    /// Whether the dialogs of this access run in the one-step procedure
    /// (security function 999, no `HKTAN`) because the bank offers no strong
    /// customer authentication over FinTS for the user: its parameter data
    /// hold no `HKTAN` from version 6 on, or its 3920 allows the one-step
    /// procedure only [PINTAN B.4.3.1, B.8.2]. Such a bank (in 2025: ING,
    /// docs/GUIDE.md "Bank specifics") allows reading with the PIN alone;
    /// no TAN method is chosen.
    pub fn uses_one_step(&self) -> bool {
        let Some(bank) = &self.bank else { return false };
        let only_one_step = !self.allowed.is_empty() && self.allowed.iter().all(|id| !id.is_two_step());
        !bank.offers_two_step() || only_one_step
    }

    /// The security function of the next authenticated dialog: the chosen
    /// TAN method, or 999 for an access that uses the one-step procedure.
    pub(crate) fn dialog_method(&self) -> Option<TanMethodId> {
        match self.selected_tan_method() {
            Some(method) => Some(method.id),
            None => self.uses_one_step().then_some(TanMethodId::ONE_STEP),
        }
    }

    /// When the parameter data were received, and whether fresh ones are
    /// due.
    pub fn parameters_age(&self) -> ParametersAge {
        self.parameters_age
    }

    /// Asks for fresh bank and user parameter data with the next dialog
    /// initialisation (it announces version 0, Formals C.3.1.3). The current
    /// data, the system id and the choices stay until the new data arrive.
    /// No I/O.
    pub fn refresh_parameters(&mut self) {
        if !self.parameters_age.refresh {
            self.parameters_age.refresh = true;
            self.touch();
        }
    }

    /// The BPD and UPD versions the next initialisation announces in
    /// `HKVVB`: those held, or 0 where fresh data are due.
    pub(crate) fn announced_versions(&self, today: Date, max_age_days: u16, authenticated: bool) -> (u16, u16) {
        let age = &self.parameters_age;
        let bank = match &self.bank {
            Some(bank) if !age.bank_due(today, max_age_days, authenticated) => bank.version(),
            _ => 0,
        };
        let user = match &self.user {
            Some(user) if authenticated && !age.user_due(today, max_age_days) => user.version(),
            _ => 0,
        };
        (bank, user)
    }

    /// The TAN medium chosen for future dialogs.
    pub fn selected_tan_medium(&self) -> Option<&TanMediumName> {
        self.tan_medium.as_ref()
    }

    /// Whether the chosen TAN method needs a TAN medium that was not chosen
    /// yet. No ordinary dialog can be opened in that situation: list the
    /// media with `Access::list_tan_media` (in the engine:
    /// `Dialog::list_tan_media`), then call [`Self::select_tan_medium`].
    pub fn tan_medium_required(&self) -> bool {
        self.tan_medium.is_none() && self.selected_tan_method().is_some_and(TanMethod::medium_required)
    }

    /// Chooses the TAN method for future dialogs. No I/O.
    ///
    /// The method is fixed for a whole dialog in its first message and must
    /// not change within it (PINTAN B.1), which is why the choice is a
    /// decision on the state and not a step in the middle of an operation.
    /// Choosing another method clears the chosen medium.
    ///
    /// # Errors
    ///
    /// [`SetupError`] if the access is not synchronised or the method is
    /// not one of [`AccessState::tan_methods`]; nothing changes then.
    pub fn select_tan_method(&mut self, id: TanMethodId) -> Result<(), SetupError> {
        if !self.tan_methods.iter().any(|method| method.id == id) {
            return Err(SetupError::UnknownTanMethod(id));
        }
        if self.tan_method != Some(id) {
            self.tan_method = Some(id);
            self.tan_medium = None;
            self.touch();
        }
        Ok(())
    }

    /// Chooses the TAN medium for future dialogs. No I/O.
    ///
    /// # Errors
    ///
    /// [`SetupError`] if the access is not synchronised or the bank knows
    /// no such medium; nothing changes then.
    pub fn select_tan_medium(&mut self, name: TanMediumName) -> Result<(), SetupError> {
        if self.tan_method.is_none() {
            return Err(SetupError::NoTanMethod);
        }
        if self.tan_medium.as_ref() != Some(&name) {
            self.tan_medium = Some(name);
            self.touch();
        }
        Ok(())
    }

    /// The failures observed for this access that select compatibility rules.
    pub fn observed(&self) -> &ObservedBehaviour {
        &self.observed
    }

    /// The access the state belongs to; `None` for a state that was never
    /// used.
    pub fn access(&self) -> Option<&AccessId> {
        self.access.as_ref()
    }

    /// Whether the state can be used for `access`: it belongs to it, or was
    /// never used.
    pub fn belongs_to(&self, access: &AccessId) -> bool {
        self.access.as_ref().is_none_or(|bound| bound == access)
    }

    /// Binds a state that was never used to `access`. Returns whether the
    /// state belongs to `access` afterwards.
    ///
    /// Binding alone is not a change worth saving: the revision stays. The
    /// binding is persisted with the next change.
    pub(crate) fn bind(&mut self, access: &AccessId) -> bool {
        if self.access.is_none() {
            self.access = Some(access.clone());
        }
        self.belongs_to(access)
    }

    fn touch(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for AccessState {
    /// Serialises the state as the bytes of [`AccessState::to_bytes`].
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.to_bytes())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for AccessState {
    /// Deserialises the bytes of [`AccessState::to_bytes`].
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = crate::persist::serde_bytes::deserialize(deserializer)?;
        Self::from_bytes(&bytes).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests;
