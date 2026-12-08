//! The persistent form of an [`AccessState`] (docs/ARCHITECTURE.md §11):
//! the envelope of [`crate::persist`] with one section per part.
//!
//! ```text
//! envelope kind 'S', sections:
//!   1  access     AccessId::to_bytes                       at most once
//!   2  bank       the BPD segments as received              at most once
//!   3  user       the UPD segments as received              at most once
//!   4  system id  UTF-8                                     at most once
//!   5  allowed    the methods of return code 3920, u16 each at most once
//!   6  method     the chosen TAN method, u16                at most once
//!   7  medium     the chosen TAN medium, UTF-8              at most once
//!   8  symptom    fields: 1 segment, 2 version, 3 code      repeated
//!   9  protocol   the negotiated "HBCI-Version", u16        at most once
//!  10  age        fields: 1 BPD received, 2 UPD received    at most once
//!                 (dates as JJJJMMTT), 3 BPD anonymous,
//!                 4 refresh requested
//! ```
//!
//! UPD of version 0 are valid for the dialog they came in only (Formals E.2
//! "UPD-Version") and are not persisted.
//!
//! Parameter data are parsed again on load, tolerantly and without the
//! deviations being reported (they were reported when the bank sent them).
//! Sections with other tags come from a newer release and are written back.
//!
//! Every state an answer of the bank can leave behind loads again: a value
//! the bank assigned (the system id, the name of the chosen TAN medium) is
//! read back in whatever shape the tolerant reading of the message kept it
//! (`from_stored`), not in the stricter format of its constructor.

use super::{AccessState, BankParameters, ParametersAge, StateError, UserParameters};
use crate::compat::{Conformance, Deviations, Symptom};
use crate::feedback::ReturnCode;
use crate::limits::Limits;
use crate::persist::{self, Fields, Found, Section};
use crate::setup::AccessId;
use crate::types::{Protocol, SegmentId, SystemId, TanMediumName, TanMethodId};
use crate::v3::segment::DecodeCx;
use crate::v3::wire::{self, SegmentBuf};

const SECTION_ACCESS: u16 = 1;
const SECTION_BANK: u16 = 2;
const SECTION_USER: u16 = 3;
const SECTION_SYSTEM_ID: u16 = 4;
const SECTION_ALLOWED: u16 = 5;
const SECTION_METHOD: u16 = 6;
const SECTION_MEDIUM: u16 = 7;
const SECTION_SYMPTOM: u16 = 8;
const SECTION_PROTOCOL: u16 = 9;
const SECTION_AGE: u16 = 10;

const SYMPTOM_SEGMENT: u16 = 1;
const SYMPTOM_VERSION: u16 = 2;
const SYMPTOM_CODE: u16 = 3;

impl AccessState {
    /// The state in its persistent form. Contains personal data, no secrets.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut sections = Vec::new();
        let mut push = |tag, bytes| sections.push(Section { tag, bytes });
        if let Some(access) = &self.access {
            push(SECTION_ACCESS, access.to_bytes());
        }
        if let Some(bank) = &self.bank {
            push(SECTION_BANK, concat(bank.segments()));
        }
        if let Some(user) = self.user.as_ref().filter(|user| user.version() != 0) {
            push(SECTION_USER, concat(user.segments()));
        }
        if let Some(system_id) = &self.system_id {
            push(SECTION_SYSTEM_ID, system_id.as_str().as_bytes().to_vec());
        }
        if !self.allowed.is_empty() {
            push(SECTION_ALLOWED, self.allowed.iter().flat_map(|id| id.get().to_be_bytes()).collect());
        }
        if let Some(method) = self.tan_method {
            push(SECTION_METHOD, method.get().to_be_bytes().to_vec());
        }
        if let Some(medium) = &self.tan_medium {
            push(SECTION_MEDIUM, medium.as_str().as_bytes().to_vec());
        }
        for symptom in self.observed.symptoms() {
            push(SECTION_SYMPTOM, encode_symptom(symptom));
        }
        if let Some(protocol) = self.protocol {
            push(SECTION_PROTOCOL, protocol.hbci_version().to_be_bytes().to_vec());
        }
        if self.parameters_age != ParametersAge::default() {
            push(SECTION_AGE, self.parameters_age.to_bytes());
        }
        sections.extend(self.preserved.iter().cloned());
        persist::encode(persist::Kind::State, &sections)
    }

    /// Loads a persisted state.
    ///
    /// `bytes` is treated as untrusted input: loading is bounded, never
    /// panics and never yields a partially loaded state. It is not
    /// authenticated; protecting stored data against tampering is the
    /// application's task.
    ///
    /// The parameter data in it are read under the default [`Limits`]; a
    /// state saved by an access with larger limits is loaded with
    /// [`AccessState::from_bytes_within`] (the drivers do that).
    ///
    /// # Errors
    ///
    /// [`StateError`] if the bytes are not a stored access state, of an unknown format version,
    /// damaged, or beyond the default [`Limits`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        Self::from_bytes_within(bytes, &Limits::default())
    }

    /// [`AccessState::from_bytes`] with the parameter data read under
    /// `limits`: those of the [`Setup`](crate::setup::Setup) the state was
    /// used with, so that what was accepted from the bank loads again.
    ///
    /// # Errors
    ///
    /// [`StateError`] if the bytes are not a stored access state, of an unknown format version,
    /// damaged, or beyond `limits`.
    pub fn from_bytes_within(bytes: &[u8], limits: &Limits) -> Result<Self, StateError> {
        let mut state = Self::default();
        let mut seen = Vec::new();
        for section in persist::decode(persist::Kind::State, bytes)? {
            if section.tag != SECTION_SYMPTOM && section.tag <= SECTION_AGE {
                if seen.contains(&section.tag) {
                    return Err(StateError::Corrupt);
                }
                seen.push(section.tag);
            }
            state.load_section(section, limits)?;
        }
        state.refresh_methods();
        Ok(state)
    }

    fn load_section(&mut self, section: Section, limits: &Limits) -> Result<(), StateError> {
        let bytes = &section.bytes;
        let named = |section: &'static str| move |error: StateError| error.in_section(section);
        match section.tag {
            SECTION_ACCESS => {
                self.access =
                    Some(AccessId::from_bytes(bytes).map_err(|_| StateError::Corrupt).map_err(named("access"))?);
            }
            SECTION_BANK => {
                let loaded = load_parameters(bytes, limits, BankParameters::from_segments);
                self.bank = Some(loaded.map_err(named("bank parameters"))?);
            }
            SECTION_USER => {
                let loaded = load_parameters(bytes, limits, UserParameters::from_segments);
                self.user = Some(loaded.map_err(named("user parameters"))?);
            }
            SECTION_SYSTEM_ID => {
                let id = text(bytes).and_then(|text| SystemId::from_stored(text).ok_or(StateError::Corrupt));
                self.system_id = Some(id.map_err(named("system id"))?);
            }
            SECTION_ALLOWED => self.allowed = allowed_methods(bytes).map_err(named("allowed TAN methods"))?,
            SECTION_METHOD => self.tan_method = Some(method(bytes).map_err(named("TAN method"))?),
            SECTION_MEDIUM => {
                let name = text(bytes).and_then(|text| TanMediumName::from_stored(text).ok_or(StateError::Corrupt));
                self.tan_medium = Some(name.map_err(named("TAN medium"))?);
            }
            SECTION_SYMPTOM => drop(self.observed.record(decode_symptom(bytes).map_err(named("observed symptom"))?)),
            SECTION_PROTOCOL => self.protocol = Some(protocol(bytes).map_err(named("protocol"))?),
            SECTION_AGE => self.parameters_age = ParametersAge::from_bytes(bytes).map_err(named("parameters age"))?,
            _ => self.preserved.push(section),
        }
        Ok(())
    }
}

/// The TAN methods the bank allowed, two bytes each.
fn allowed_methods(bytes: &[u8]) -> Result<Vec<TanMethodId>, StateError> {
    let chunks = bytes.chunks_exact(2);
    if !chunks.remainder().is_empty() {
        return Err(StateError::Corrupt);
    }
    chunks.map(method).collect()
}

/// The segments one after the other, as on the wire.
fn concat(segments: &[SegmentBuf]) -> Vec<u8> {
    segments.iter().flat_map(|segment| segment.as_bytes().iter().copied()).collect()
}

/// Parses stored parameter segments again.
fn load_parameters<T>(
    bytes: &[u8],
    limits: &Limits,
    build: impl FnOnce(Vec<SegmentBuf>, &mut DecodeCx<'_>) -> Result<T, crate::v3::segment::SegmentError>,
) -> Result<T, StateError> {
    let mut deviations = Deviations::within(limits);
    let message = wire::parse(bytes, limits, &mut deviations).map_err(|error| match error {
        wire::WireError::Limit(limit) => StateError::Limit(limit),
        _ => StateError::Corrupt,
    })?;
    let segments = message.segments().map(|segment| segment.to_owned_segment()).collect();
    let mut cx = DecodeCx::new(Conformance::Tolerant, &mut deviations).within(limits);
    build(segments, &mut cx).map_err(|_| StateError::Corrupt)
}

fn text(bytes: &[u8]) -> Result<String, StateError> {
    std::str::from_utf8(bytes).map(str::to_owned).map_err(|_| StateError::Corrupt)
}

fn method(bytes: &[u8]) -> Result<TanMethodId, StateError> {
    let code = <[u8; 2]>::try_from(bytes).map(u16::from_be_bytes).map_err(|_| StateError::Corrupt)?;
    TanMethodId::new(code).map_err(|_| StateError::Corrupt)
}

fn protocol(bytes: &[u8]) -> Result<Protocol, StateError> {
    match <[u8; 2]>::try_from(bytes).map(u16::from_be_bytes) {
        Ok(220) => Ok(Protocol::Hbci220),
        Ok(300) => Ok(Protocol::FinTs300),
        Ok(410) => Ok(Protocol::FinTs410),
        _ => Err(StateError::Corrupt),
    }
}

fn encode_symptom(symptom: &Symptom) -> Vec<u8> {
    Fields::new()
        .text(SYMPTOM_SEGMENT, symptom.segment.as_str())
        .number(SYMPTOM_VERSION, u64::from(symptom.version))
        .number(SYMPTOM_CODE, u64::from(symptom.code.get()))
        .finish()
}

fn decode_symptom(bytes: &[u8]) -> Result<Symptom, StateError> {
    let found = Found::read(bytes)?;
    let segment = SegmentId::new(&found.required_text(SYMPTOM_SEGMENT)?).map_err(|_| StateError::Corrupt)?;
    let code = ReturnCode::new(found.required_number(SYMPTOM_CODE)?).map_err(|_| StateError::Corrupt)?;
    Ok(Symptom::new(segment, found.required_number(SYMPTOM_VERSION)?, code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{BankCode, UserId};

    fn access(user: &str) -> AccessId {
        AccessId::new(BankCode::germany("10010010").unwrap(), UserId::new(user).unwrap(), None)
    }

    #[test]
    fn an_empty_state_round_trips_through_its_bytes() {
        let bytes = AccessState::new().to_bytes();
        assert_eq!(AccessState::from_bytes(&bytes).unwrap(), AccessState::new());
    }

    #[test]
    fn sections_of_a_newer_release_survive_a_round_trip() {
        let sections = [Section { tag: 0x7001, bytes: b"future".to_vec() }];
        let newer = persist::encode(persist::Kind::State, &sections);
        let state = AccessState::from_bytes(&newer).unwrap();
        assert_eq!(state.to_bytes(), newer);
    }

    #[test]
    fn a_state_remembers_the_access_it_was_bound_to() {
        let mut state = AccessState::new();
        assert!(state.access().is_none());
        assert!(state.belongs_to(&access("user")) && state.belongs_to(&access("other")));

        assert!(state.bind(&access("user")));
        assert_eq!(state.revision(), 0, "binding alone is not a change to save");
        assert!(!state.bind(&access("other")), "a bound state is not bound again");
        assert_eq!(state.access(), Some(&access("user")));

        let loaded = AccessState::from_bytes(&state.to_bytes()).unwrap();
        assert_eq!(loaded, state);
        assert!(loaded.belongs_to(&access("user")) && !loaded.belongs_to(&access("other")));
    }

    #[test]
    fn damaged_or_repeated_sections_are_corrupt_and_named() {
        // The error says which section failed.
        let damaged = [Section { tag: SECTION_ACCESS, bytes: b"\x01".to_vec() }];
        let bytes = persist::encode(persist::Kind::State, &damaged);
        assert_eq!(AccessState::from_bytes(&bytes), Err(StateError::CorruptSection { section: "access" }));

        let twice = vec![Section { tag: SECTION_ACCESS, bytes: access("u").to_bytes() }; 2];
        let bytes = persist::encode(persist::Kind::State, &twice);
        assert_eq!(AccessState::from_bytes(&bytes), Err(StateError::Corrupt));

        for (tag, bytes, section) in [
            (SECTION_METHOD, vec![0x03], "TAN method"),
            (SECTION_ALLOWED, vec![3, 0x90, 1], "allowed TAN methods"),
            (SECTION_BANK, b"HIBPA".to_vec(), "bank parameters"),
        ] {
            let bytes = persist::encode(persist::Kind::State, &[Section { tag, bytes }]);
            assert_eq!(AccessState::from_bytes(&bytes), Err(StateError::CorruptSection { section }), "section {tag}");
        }
    }

    #[test]
    fn stored_parameters_are_read_within_the_limits_given() {
        // Parameter data accepted under the setup's limits are
        // read again under the same limits, not under the defaults.
        let upd = load_parameters(b"HIUPA:4:4:3+testuser+7+0'", &Limits::default(), UserParameters::from_segments);
        let state = AccessState { user: Some(upd.unwrap()), ..AccessState::default() };
        let bytes = state.to_bytes();
        let tight = Limits { max_message_len: 8, ..Limits::default() };
        assert!(AccessState::from_bytes_within(&bytes, &Limits::default()).is_ok());
        assert!(matches!(AccessState::from_bytes_within(&bytes, &tight), Err(StateError::Limit(_))));
    }

    #[test]
    fn choices_and_learned_behaviour_survive_a_round_trip() {
        let mut state = AccessState::new();
        state.bind(&access("user"));
        state.system_id = Some(SystemId::new("SYSID0001").unwrap());
        state.allowed = vec![TanMethodId::new(912).unwrap()];
        state.tan_method = Some(TanMethodId::new(912).unwrap());
        state.tan_medium = Some(TanMediumName::new("Handy").unwrap());
        state.protocol = Some(Protocol::FinTs300);
        state.observed.record(Symptom::new(SegmentId::from_static("HKTAN"), 7, ReturnCode::new(9010).unwrap()));
        state.parameters_age.refresh = true;

        let loaded = AccessState::from_bytes(&state.to_bytes()).unwrap();
        assert_eq!(loaded, state);
    }

    /// Values as the tolerant reading of a bank's message keeps them: a
    /// blank at either end, a control character, more characters than the
    /// format allows; and one in the format with a character above U+007F.
    const AS_RECEIVED: [&str; 5] =
        ["SYSID0001 ", " SYSID0001", "SYSID000\0", "0123456789012345678901234567890123", "M\u{fc}ller"];

    #[test]
    fn a_system_id_outside_its_format_survives_a_round_trip() {
        // docs/ARCHITECTURE.md §14.1: the ids the client echoes are read
        // byte for byte, so the state holds what the bank sent.
        for id in AS_RECEIVED {
            let state = AccessState { system_id: Some(SystemId::from_wire(id.to_owned())), ..AccessState::default() };
            assert_eq!(AccessState::from_bytes(&state.to_bytes()).as_ref(), Ok(&state), "{id:?}");
        }
    }

    #[test]
    fn a_tan_medium_named_outside_its_format_survives_a_round_trip() {
        // The name comes from the bank's list of media (`HITAB`) and is
        // chosen as it was read.
        for name in AS_RECEIVED {
            let method = TanMethodId::new(912).unwrap();
            let mut state = AccessState { allowed: vec![method], tan_method: Some(method), ..AccessState::default() };
            state.select_tan_medium(TanMediumName::from_wire(name.to_owned())).unwrap();
            let loaded = AccessState::from_bytes(&state.to_bytes());
            let chosen = loaded.as_ref().map(|loaded| loaded.selected_tan_medium().map(TanMediumName::as_str));
            assert_eq!(chosen, Ok(Some(name)));
        }
    }

    #[test]
    fn a_text_no_message_can_hold_is_corrupt() {
        // Empty, not UTF-8, or a character outside ISO 8859-1.
        for (tag, section) in [(SECTION_SYSTEM_ID, "system id"), (SECTION_MEDIUM, "TAN medium")] {
            for bytes in [Vec::new(), vec![0xFF], "\u{20ac}".as_bytes().to_vec()] {
                let stored = persist::encode(persist::Kind::State, &[Section { tag, bytes }]);
                assert_eq!(AccessState::from_bytes(&stored), Err(StateError::CorruptSection { section }));
            }
        }
    }

    #[test]
    fn stored_parameters_are_decoded_within_the_limits_given() {
        // The segments are decoded one by one under the limits of the
        // setup too, as they were when the bank sent them.
        let limits = Limits::default().with_max_message_len(Limits::default().max_message_len() * 2);
        let decoded_within = load_parameters(b"HIUPA:4:4:3+testuser+7+0'", &limits, |_, cx| Ok(cx.limits().clone()));
        assert_eq!(decoded_within, Ok(limits));
    }

    #[test]
    fn user_parameters_of_version_0_are_not_persisted() {
        // [Formals E.2] "UPD-Version" 0: valid for the dialog only.
        let upd =
            load_parameters(b"HIUPA:4:4:3+testuser+0+0'", &Limits::default(), UserParameters::from_segments).unwrap();
        let state = AccessState { user: Some(upd), ..AccessState::default() };
        assert!(AccessState::from_bytes(&state.to_bytes()).unwrap().user().is_none());
    }

    #[test]
    fn foreign_bytes_are_refused() {
        assert_eq!(AccessState::from_bytes(b"{\"json\": true}"), Err(StateError::NotRecognised));
        assert_eq!(AccessState::from_bytes(b"HBC"), Err(StateError::Truncated));
    }
}
