//! What a bank's answer teaches the state: new parameter data, a system id,
//! the TAN methods allowed for the user. The engine collects it while it
//! reads an answer ([`Learned`]) and applies it in one step, which bumps the
//! revision once if anything changed.

use super::{AccessState, BankParameters, TanMethod, UserParameters};
use crate::compat::Symptom;
use crate::setup::AccessId;
use crate::types::{Date, Protocol, SystemId, TanMethodId};

/// What one answer of the bank says about the access.
#[derive(Debug, Default)]
pub(crate) struct Learned {
    /// New bank parameter data (`HIBPA` and the segments after it;
    /// Formals C.3.2.2: "Die BPD werden sofort aktiv").
    pub(crate) bank: Option<BankParameters>,
    /// New user parameter data (Formals C.3.2.3).
    pub(crate) user: Option<UserParameters>,
    /// The system id of a synchronisation (`HISYN`, Formals C.8.2.2).
    pub(crate) system_id: Option<SystemId>,
    /// The security functions allowed for the user (return code 3920,
    /// PINTAN B.8.2).
    pub(crate) allowed: Option<Vec<TanMethodId>>,
    /// The bank refused the system id and asks for a new one (9391, Codes
    /// B.4 "Neue Kundensystem-ID holen").
    pub(crate) system_id_refused: bool,
    /// The bank refused the TAN medium of the initialisation (9955; at
    /// Sparkassen "Die Gerätebezeichnung ist unbekannt").
    pub(crate) medium_refused: bool,
    /// The bank wants an order with a payee check that the parameter data
    /// do not offer (9076, VOP B): they are out of date.
    pub(crate) parameters_outdated: bool,
    /// A request failed in a way that selects compatibility rules.
    pub(crate) symptom: Option<Symptom>,
    /// The day the answer arrived.
    pub(crate) received_on: Option<Date>,
    /// The answer belongs to an anonymous dialog.
    pub(crate) anonymous: bool,
}

/// What applying a [`Learned`] changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    /// The bank assigned a system id that differs from the one held before.
    pub(crate) system_id: bool,
}

impl AccessState {
    /// Applies what an answer of the bank taught about `access`. The state
    /// is bound to the access with the first change.
    pub(crate) fn learn(&mut self, access: &AccessId, learned: Learned) -> Changes {
        let mut changes = Changes::default();
        let mut changed = self.learn_parameters(&learned);
        if let Some(bank) = learned.bank {
            if self.bank.as_ref() != Some(&bank) {
                self.protocol = bank.protocols().contains(&Protocol::FinTs300).then_some(Protocol::FinTs300);
                self.bank = Some(bank);
                changed = true;
            }
        }
        if let Some(user) = learned.user {
            changed |= self.user.as_ref() != Some(&user);
            self.user = Some(user);
        }
        if let Some(system_id) = learned.system_id {
            changes.system_id = self.system_id.as_ref() != Some(&system_id);
            changed |= changes.system_id;
            self.system_id = Some(system_id);
        }
        if learned.system_id_refused && self.system_id.take().is_some() {
            changed = true;
        }
        if learned.medium_refused && self.tan_medium.take().is_some() {
            changed = true;
        }
        if learned.parameters_outdated && !self.parameters_age.refresh {
            self.parameters_age.refresh = true;
            changed = true;
        }
        if let Some(allowed) = learned.allowed {
            changed |= self.allowed != allowed;
            self.allowed = allowed;
        }
        if let Some(symptom) = learned.symptom {
            changed |= self.observed.record(symptom);
        }
        if changed {
            self.refresh_methods();
            self.bind(access);
            self.touch();
        }
        changes
    }

    /// Notes when parameter data arrived; whether that changed the state.
    /// Fresh BPD in an authenticated dialog fulfil a requested refresh.
    fn learn_parameters(&mut self, learned: &Learned) -> bool {
        let before = self.parameters_age;
        let age = &mut self.parameters_age;
        if let Some(bank) = &learned.bank {
            age.bank_received = learned.received_on.or(age.bank_received);
            age.bank_reduced = learned.anonymous && bank.lacks_pin_tan_parameters();
            age.refresh &= learned.anonymous;
        }
        if learned.user.is_some() {
            age.user_received = learned.received_on.or(age.user_received);
        }
        before != self.parameters_age
    }

    /// Records a symptom of the access outside an answer's parameter data.
    pub(crate) fn observe(&mut self, symptom: Symptom) {
        if self.observed.record(symptom) {
            self.touch();
        }
    }

    /// Selects the only two-step method allowed for the user, if exactly
    /// one is and none is selected (docs/ARCHITECTURE.md §10.2). Returns
    /// whether it did.
    pub(crate) fn select_only_method(&mut self) -> bool {
        match self.tan_methods.as_slice() {
            [only] if self.tan_method.is_none() => {
                self.tan_method = Some(only.id);
                self.touch();
                true
            }
            _ => false,
        }
    }

    /// Derives the allowed methods from the method ids of 3920 and the
    /// parameters in the BPD. A chosen method that is no longer allowed is
    /// no longer chosen (PINTAN B.8.2: the client checks the methods at every
    /// initialisation).
    ///
    /// While the bank never sent 3920, every method the BPD describe is
    /// offered, unconfirmed (banks that refuse the one-step
    /// dialog never send 3920 before a method is chosen).
    pub(super) fn refresh_methods(&mut self) {
        self.tan_methods = match &self.bank {
            Some(bank) if self.allowed.is_empty() => {
                bank.methods().map(|method| TanMethod::of(method, false)).collect()
            }
            Some(bank) => self
                .allowed
                .iter()
                .filter_map(|id| bank.method(*id))
                .map(|method| TanMethod::of(method, true))
                .collect(),
            None => Vec::new(),
        };
        let offered = |id: &TanMethodId| self.tan_methods.iter().any(|method| method.id == *id);
        let still_allowed = |id: &TanMethodId| self.allowed.contains(id) || (self.allowed.is_empty() && offered(id));
        if self.tan_method.is_some_and(|id| !still_allowed(&id)) {
            self.tan_method = None;
            self.tan_medium = None;
        }
    }
}
