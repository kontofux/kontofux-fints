//! What a challenge holds for the engine: the dialog and how to go on with
//! the suspended request (docs/ARCHITECTURE.md §10.3), and their persisted
//! form inside a persisted challenge.

use std::marker::PhantomData;

use super::handle::DialogContext;
use super::resubmission::Resubmission;
use super::{Authenticated, Dialog};
use crate::compat::{ObservedBehaviour, Profile, Subject};
use crate::limits::Limits;
use crate::persist::{Fields, Found};
use crate::setup::{AccessId, Setup};
use crate::state::StateError;
use crate::types::{DialogId, Protocol, SegmentId, SystemId, TanMethodId};

/// How a suspended request goes on: the bank's reference of the order and
/// what the next `HKTAN` must say (PINTAN B.4.2, B.5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Continuation {
    /// "Auftragsreferenz" from `HITAN` (an ..35).
    pub(crate) order_reference: String,
    /// The segment the authentication refers to ("Segmentkennung").
    pub(crate) authorised: SegmentId,
    /// The `HKTAN` version of the dialog.
    pub(crate) hktan_version: u16,
    /// The suspended request opened the dialog (a login, a
    /// synchronisation, the TAN media dialog).
    pub(crate) initialisation: bool,
    /// Status requests answered with "still pending" so far (PINTAN
    /// B.4.2.2).
    pub(crate) polls: u32,
    /// "Maximale Anzahl Statusabfragen"; `None` for no limit.
    pub(crate) max_polls: Option<u32>,
    /// The VoP-ID to confirm with `HKVPA` in the same message as the answer:
    /// an order that waived the Verification of Payee is authorised together
    /// with its confirmation, without being submitted again [VOP C.10.7,
    /// "Opt-Out"; C.10.7.2].
    pub(crate) confirm: Option<Vec<u8>>,
}

/// How a suspended operation goes on: by answering the bank's challenge, or
/// by sending the order again after a Verification of Payee
/// ([`Resubmission`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Next {
    /// `HKTAN` process 2 or S.
    Answer(Continuation),
    /// `HKVPA` with the order, or `HKVPP` alone to ask for a pending result.
    Payee(Resubmission),
}

impl Next {
    /// The continuation of a challenge that is answered with `HKTAN`.
    pub(crate) fn answer(&self) -> Option<&Continuation> {
        match self {
            Self::Answer(continuation) => Some(continuation),
            Self::Payee(_) => None,
        }
    }

    /// Whether the suspended request opened the dialog.
    pub(crate) fn initialisation(&self) -> bool {
        self.answer().is_some_and(|continuation| continuation.initialisation)
    }
}

impl Continuation {
    /// How many status requests the bank still allows.
    pub(crate) fn polls_left(&self) -> Option<u32> {
        self.max_polls.map(|max| max.saturating_sub(self.polls))
    }
}

const ORDER_REFERENCE: u16 = 1;
const AUTHORISED: u16 = 2;
const HKTAN_VERSION: u16 = 3;
const INITIALISATION: u16 = 4;
const POLLS: u16 = 6;
const MAX_POLLS: u16 = 7;
const CONFIRM: u16 = 8;

impl Continuation {
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut fields = Fields::new();
        fields
            .text(ORDER_REFERENCE, &self.order_reference)
            .text(AUTHORISED, self.authorised.as_str())
            .number(HKTAN_VERSION, u64::from(self.hktan_version))
            .flag(INITIALISATION, self.initialisation)
            .number(POLLS, u64::from(self.polls));
        if let Some(max) = self.max_polls {
            fields.number(MAX_POLLS, u64::from(max));
        }
        if let Some(vop_id) = &self.confirm {
            fields.bytes(CONFIRM, vop_id.clone());
        }
        fields.finish()
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        let found = Found::read(bytes)?;
        let order_reference = found.required_text(ORDER_REFERENCE)?;
        if order_reference.is_empty() || order_reference.chars().count() > 35 {
            return Err(StateError::Corrupt);
        }
        Ok(Self {
            order_reference,
            authorised: SegmentId::new(&found.required_text(AUTHORISED)?).map_err(|_| StateError::Corrupt)?,
            hktan_version: found.required_number(HKTAN_VERSION)?,
            initialisation: found.flag(INITIALISATION)?,
            polls: found.required_number(POLLS)?,
            max_polls: found.number(MAX_POLLS)?.map(u32::try_from).transpose().map_err(|_| StateError::Corrupt)?,
            confirm: found.bytes(CONFIRM)?.map(<[u8]>::to_vec),
        })
    }
}

const DIALOG_ID: u16 = 1;
const NEXT_MESSAGE: u16 = 2;
const PROTOCOL: u16 = 3;
const METHOD: u16 = 4;
const OWNER: u16 = 5;
const SYSTEM_ID: u16 = 6;

impl Dialog<Authenticated> {
    /// The dialog in the persisted form of a challenge: its place in the
    /// protocol and its access. How answers are read (limits, quirks) is not
    /// kept: it comes from the setup the dialog is resumed with.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut fields = Fields::new();
        fields
            .text(DIALOG_ID, self.id.as_str())
            .number(NEXT_MESSAGE, u64::from(self.next_message))
            .number(PROTOCOL, u64::from(self.protocol.hbci_version()))
            .number(METHOD, u64::from(self.method.get()))
            .bytes(OWNER, self.context.owner.to_bytes());
        if let Some(system_id) = &self.context.system_id {
            fields.text(SYSTEM_ID, system_id.as_str());
        }
        fields.finish()
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        let found = Found::read(bytes)?;
        let corrupt = |_| StateError::Corrupt;
        let protocol = match found.required_number::<u16>(PROTOCOL)? {
            300 => Protocol::FinTs300,
            _ => return Err(StateError::Corrupt),
        };
        let owner = AccessId::from_bytes(found.bytes(OWNER)?.ok_or(StateError::Corrupt)?).map_err(corrupt)?;
        // The ids are the bank's and kept as it sent them: read back as
        // they were written, not in the format of their constructors.
        let system_id = found.text(SYSTEM_ID)?.map(|id| SystemId::from_stored(id).ok_or(StateError::Corrupt));
        let system_id = system_id.transpose()?;
        let context =
            DialogContext { owner, system_id, limits: Limits::default(), profile: Profile::default(), resolved: false };
        Ok(Self {
            id: DialogId::from_stored(found.required_text(DIALOG_ID)?).ok_or(StateError::Corrupt)?,
            next_message: found.required_number(NEXT_MESSAGE)?,
            protocol,
            method: TanMethodId::new(found.required_number(METHOD)?).map_err(corrupt)?,
            context: Box::new(context),
            end_sealing: crate::security::Sealing::Signed,
            clear_answers: false,
            // A challenge, the only dialog kept as bytes, exists under
            // PIN/TAN only: RAH-10 has no TAN (HBCI B.1.1).
            mechanism: crate::security::SecurityMethod::Pin,
            seat: None,
            again: None,
            phase: PhantomData,
        })
    }

    /// Takes over how answers are read from `setup`, for a dialog that
    /// comes back from a challenge. A challenge that never left the process
    /// keeps the profile its dialog was opened with; one
    /// loaded from bytes is resolved from the setup alone: the bank's name
    /// and the observed behaviour are not known here, so rules keyed on them
    /// apply from the next dialog the access opens.
    pub(crate) fn read_as(&mut self, setup: &Setup) {
        self.context.limits = setup.limits().clone();
        if !self.context.resolved {
            let observed = ObservedBehaviour::new();
            let subject = Subject::new(setup.bank(), None, &observed);
            self.context.profile = Profile::resolve(setup.quirks(), &subject, setup.conformance());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::Product;
    use crate::types::{BankCode, ProductId, UserId};

    fn setup() -> Setup {
        Setup::builder(BankCode::germany("12345678").unwrap(), UserId::new("testuser").unwrap())
            .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
            .build()
            .unwrap()
    }

    #[test]
    fn a_continuation_round_trips() {
        let continuation = Continuation {
            order_reference: "ORDERREF0001".to_owned(),
            authorised: SegmentId::from_static("HKIDN"),
            hktan_version: 7,
            initialisation: true,
            polls: 2,
            max_polls: Some(5),
            confirm: Some(b"VOPID001".to_vec()),
        };
        assert_eq!(Continuation::from_bytes(&continuation.to_bytes()).unwrap(), continuation);
        assert_eq!(continuation.polls_left(), Some(3));
    }

    #[test]
    fn a_dialog_round_trips_with_its_access_and_system_id() {
        let context =
            DialogContext::new(&setup(), &crate::state::AccessState::new(), Some(SystemId::new("SYSID0001").unwrap()));
        let dialog = Dialog::<Authenticated>::opened(
            DialogId::new("DIALOG0001").unwrap(),
            Protocol::FinTs300,
            TanMethodId::new(912).unwrap(),
            crate::security::SecurityMethod::Pin,
            Box::new(context),
        );
        let loaded = Dialog::<Authenticated>::from_bytes(&dialog.to_bytes()).unwrap();
        assert_eq!((loaded.id(), loaded.next_message_number(), loaded.method), (dialog.id(), 2, dialog.method));
        assert!(loaded.belongs_to(&setup()));
        assert_eq!(loaded.context.system_id, dialog.context.system_id);
    }

    #[test]
    fn a_dialog_with_ids_outside_their_format_round_trips() {
        // docs/ARCHITECTURE.md §14.1: the ids the client echoes are read
        // byte for byte; the dialog of a challenge holds what the bank sent.
        for id in ["ID0001 ", " ID0001", "ID000\0", "0123456789012345678901234567890123"] {
            let system_id = Some(SystemId::from_wire(id.to_owned()));
            let context = DialogContext::new(&setup(), &crate::state::AccessState::new(), system_id);
            let dialog = Dialog::<Authenticated>::opened(
                DialogId::from_wire(id.to_owned()),
                Protocol::FinTs300,
                TanMethodId::new(912).unwrap(),
                crate::security::SecurityMethod::Pin,
                Box::new(context),
            );
            let loaded = Dialog::<Authenticated>::from_bytes(&dialog.to_bytes()).unwrap();
            assert_eq!(loaded.id(), dialog.id(), "{id:?}");
            assert_eq!(loaded.context.system_id, dialog.context.system_id, "{id:?}");
        }
    }

    #[test]
    fn damaged_continuations_are_corrupt() {
        assert!(Continuation::from_bytes(&Fields::new().text(ORDER_REFERENCE, "x").finish()).is_err());
        assert!(Dialog::<Authenticated>::from_bytes(b"\x00").is_err());
    }
}
