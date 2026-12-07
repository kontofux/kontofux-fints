//! Loading persisted values from untrusted bytes: `AccessState`, a
//! `Challenge` of a known operation, an `AnyChallenge`, and the record a
//! store keeps (through `AccessBuilder::load`, the only way in). Each
//! [`Kind`] has a known-good value of the golden exchanges (or, for the
//! record, of a mock-bank run) as the base of a patch.
//!
//! Invariants: loading never panics, and what loads persists again into
//! bytes that load to the same value.

use std::sync::OnceLock;

use kontofux_fints::blocking::{self, Access};
use kontofux_fints::op::CreditTransfer;
use kontofux_fints::sca::{AnyChallenge, Challenge, Step};
use kontofux_fints::setup::{AccessId, Setup};
use kontofux_fints::state::AccessState;
use kontofux_fints::store::{self, Durability, Generation, Record};
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::engine::{business_state, login_challenge, transfer_challenge};

/// What is loaded. The selector of the fuzz input picks one (modulo the
/// count).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `AccessState::from_bytes`.
    State,
    /// `Challenge::<Login>::from_bytes` of a TAN challenge.
    LoginTan,
    /// `Challenge::<Login>::from_bytes` of a decoupled challenge.
    LoginDecoupled,
    /// `Challenge::<CreditTransfer>::from_bytes` of a TAN challenge.
    TransferTan,
    /// `Challenge::<CreditTransfer>::from_bytes` of a payee confirmation.
    TransferPayee,
    /// `AnyChallenge::from_bytes`.
    Any,
    /// The record of a store, loaded by `AccessBuilder::load`.
    Record,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Self; 7] = [
        Self::State,
        Self::LoginTan,
        Self::LoginDecoupled,
        Self::TransferTan,
        Self::TransferPayee,
        Self::Any,
        Self::Record,
    ];

    /// The kind of a selector.
    pub fn of(selector: u8) -> Self {
        Self::ALL[usize::from(selector) % Self::ALL.len()]
    }

    /// The known-good bytes of this kind.
    pub fn base(self) -> &'static [u8] {
        static BASES: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
        let bases = BASES.get_or_init(|| Self::ALL.iter().map(|kind| kind.make_base()).collect());
        let index = Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0);
        &bases[index]
    }

    fn make_base(self) -> Vec<u8> {
        match self {
            Self::State => business_state().to_bytes(),
            Self::LoginTan => login_challenge(912).to_bytes(),
            Self::LoginDecoupled => login_challenge(913).to_bytes(),
            Self::TransferTan | Self::Any => transfer_challenge(false).to_bytes(),
            Self::TransferPayee => transfer_challenge(true).to_bytes(),
            Self::Record => mock_record(),
        }
    }

    /// Loads `bytes` as this kind, as they are and with the envelope's
    /// length and checksum written anew, so that the readers behind the
    /// checksum see the mutation too; returns whether either loaded.
    pub fn load(self, bytes: &[u8]) -> bool {
        let raw = self.load_exactly(bytes);
        self.load_exactly(&resealed(bytes)) || raw
    }

    fn load_exactly(self, bytes: &[u8]) -> bool {
        match self {
            Self::State => state(bytes),
            Self::LoginTan | Self::LoginDecoupled => challenge::<kontofux_fints::dialog::Login>(bytes),
            Self::TransferTan | Self::TransferPayee => challenge::<CreditTransfer>(bytes),
            Self::Any => any(bytes),
            Self::Record => record(bytes),
        }
    }
}

/// `bytes` with the envelope's body length and CRC-32 made to fit
/// ("HBCI", kind, format, body length, sections, CRC-32 over the rest).
fn resealed(bytes: &[u8]) -> Vec<u8> {
    let mut sealed = bytes.to_vec();
    let Some(body) = sealed.len().checked_sub(15) else { return sealed };
    sealed[7..11].copy_from_slice(&u32::try_from(body).unwrap_or(u32::MAX).to_be_bytes());
    let covered = sealed.len() - 4;
    let mut crc = u32::MAX;
    for byte in &sealed[..covered] {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    sealed[covered..].copy_from_slice(&(!crc).to_be_bytes());
    sealed
}

fn state(bytes: &[u8]) -> bool {
    let Ok(state) = AccessState::from_bytes(bytes) else { return false };
    assert_state_round_trip(&state.to_bytes());
    true
}

/// Persisted state bytes load, and persist again into the same bytes (the
/// canonical form; the in-memory revision is not part of it).
pub(crate) fn assert_state_round_trip(bytes: &[u8]) {
    let reloaded = AccessState::from_bytes(bytes).map(|state| state.to_bytes());
    assert_eq!(reloaded.as_deref(), Ok(bytes), "persisted state round-trips");
}

fn challenge<O: kontofux_fints::dialog::Operation>(bytes: &[u8]) -> bool {
    let Ok(challenge) = Challenge::<O>::from_bytes(bytes) else { return false };
    let again = challenge.to_bytes();
    let reloaded = Challenge::<O>::from_bytes(&again).map(|challenge| challenge.to_bytes());
    assert_eq!(reloaded.as_ref(), Ok(&again), "a loaded challenge round-trips");
    true
}

fn any(bytes: &[u8]) -> bool {
    let Ok(any) = AnyChallenge::from_bytes(bytes) else { return false };
    let _ = (any.kind(), any.reference());
    true
}

/// A store that holds exactly the fuzz bytes as the record of any access.
struct FuzzStore(Vec<u8>);

impl blocking::Store for FuzzStore {
    fn load(&mut self, _access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(Some(Record::new(Generation::new(1), self.0.clone())))
    }

    fn replace(&mut self, _: &AccessId, _: Option<Generation>, _: &Record, _: Durability) -> Result<(), store::Error> {
        Ok(())
    }
}

fn record(bytes: &[u8]) -> bool {
    let setup = record_setup();
    let Ok(access) = Access::builder(setup.clone(), ()).store(FuzzStore(bytes.to_vec())).load() else { return false };
    let _ = (access.orders_in_doubt(), access.accepted_orders(), access.unsaved());
    // The challenge section is checked when it is used, not when the
    // record loads: a damaged one fails to downcast.
    if let Some(pending) = access.pending_challenge() {
        let _ = pending.reference();
        let _ = pending.downcast::<CreditTransfer>();
    }
    assert_state_round_trip(&access.state().to_bytes());
    true
}

/// The setup of the mock bank the record belongs to.
fn record_setup() -> &'static Setup {
    static SETUP: OnceLock<Setup> = OnceLock::new();
    SETUP.get_or_init(|| MockBank::new(Scenario::new()).setup())
}

/// The record of a mock-bank run: state, the pending TAN challenge of a
/// transfer and its intent.
fn mock_record() -> Vec<u8> {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut access = Access::builder(bank.setup(), bank.clone())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .store(store.clone())
        .load()
        .expect("an empty store loads");
    let credentials = fixtures::credentials();
    let Ok(Step::Done(_)) = access.synchronize(&credentials) else { panic!("the mock bank synchronises") };
    let method = access.state().tan_methods().first().expect("a TAN method").id();
    access.select_tan_method(method).expect("select");
    let Ok(Step::Done(_)) = access.open(&credentials) else { panic!("the mock bank logs in") };
    let transfer = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"))
        .with_reference(fixtures::order_ref(1));
    let Ok(Step::Challenge(_)) = access.execute(&credentials, transfer) else {
        panic!("the mock transfer asks for a TAN");
    };
    store.record(bank.setup().access()).expect("a record").into_bytes()
}
