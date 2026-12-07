//! The persisted form of a challenge (docs/ARCHITECTURE.md §10.3) and
//! [`AnyChallenge`], a persisted challenge whose operation is not known
//! statically.
//!
//! ```text
//! envelope kind 'C' (crate::persist), sections:
//!   1  kind          the operation kind, u8                 exactly once
//!   2  reference     the application's OrderRef, UTF-8      at most once
//!   3  dialog        the dialog (crate::dialog)             exactly once
//!   4  continuation  how a TAN or decoupled challenge goes on
//!                    (crate::dialog)                        or section 6
//!   5  prompt        what the challenge shows (`prompt`)    exactly once
//!   6  resubmission  how a payee challenge goes on: the order
//!                    and the next step (crate::dialog)      or section 4
//!   7  payee         the payee check of the order (`prompt`) at most once
//!   8  segment       the request segment of a custom operation,
//!                    `ID:version` in ASCII, e.g. `HKXYZ:3`  exactly for
//!                                                           kind Custom
//!   9  acts on       the bank's id of the order the request
//!                    acts on (a cancellation), UTF-8        at most once
//!  10  alone         empty: the dialog is one of its own call,
//!                    ended when the operation is done      at most once
//! ```
//!
//! A reader ignores sections it does not know, so section 9 is read as
//! nothing by a version before it.
//!
//! No PIN, no TAN. Payment data and the bank's texts are included.

mod prompt;

use std::fmt;

use self::prompt::{StoredPrompt, check_bytes, decoupled_prompt, payee_prompt, read_check, read_prompt, tan_prompt};
use super::{Challenge, DecoupledInner, PayeeInner, Suspended, TanInner};
use crate::dialog::{Authenticated, Continuation, Dialog, Next, Operation, OperationKind, Resubmission};
use crate::persist::{self, Section};
use crate::state::StateError;
use crate::types::{OrderRef, SegmentId};

const SECTION_KIND: u16 = 1;
const SECTION_REFERENCE: u16 = 2;
const SECTION_DIALOG: u16 = 3;
const SECTION_CONTINUATION: u16 = 4;
const SECTION_PROMPT: u16 = 5;

const SECTION_RESUBMISSION: u16 = 6;
const SECTION_PAYEE: u16 = 7;
const SECTION_SEGMENT: u16 = 8;
const SECTION_ACTS_ON: u16 = 9;
const SECTION_ALONE: u16 = 10;

impl Suspended {
    /// The persisted form, with the prompt of the challenge.
    fn to_sections(&self, prompt: Vec<u8>) -> Vec<u8> {
        let mut sections = vec![Section { tag: SECTION_KIND, bytes: vec![self.kind.code()] }];
        if let Some(reference) = &self.reference {
            sections.push(Section { tag: SECTION_REFERENCE, bytes: reference.as_str().as_bytes().to_vec() });
        }
        if let Some((id, version)) = self.segment {
            sections.push(Section { tag: SECTION_SEGMENT, bytes: format!("{id}:{version}").into_bytes() });
        }
        if let Some(order_id) = &self.acts_on {
            sections.push(Section { tag: SECTION_ACTS_ON, bytes: order_id.as_bytes().to_vec() });
        }
        sections.push(Section { tag: SECTION_DIALOG, bytes: self.dialog.to_bytes() });
        sections.push(match &self.next {
            Next::Answer(continuation) => Section { tag: SECTION_CONTINUATION, bytes: continuation.to_bytes() },
            Next::Payee(resubmission) => Section { tag: SECTION_RESUBMISSION, bytes: resubmission.to_bytes() },
        });
        sections.push(Section { tag: SECTION_PROMPT, bytes: prompt });
        if let Some(check) = &self.payee {
            sections.push(Section { tag: SECTION_PAYEE, bytes: check_bytes(check) });
        }
        if self.alone {
            sections.push(Section { tag: SECTION_ALONE, bytes: Vec::new() });
        }
        persist::encode(persist::Kind::Challenge, &sections)
    }
}

impl<O: Operation> Challenge<O> {
    /// The challenge in its persistent form: everything needed to show the
    /// prompt again and to resume, in this process or another one.
    ///
    /// No PIN, no TAN; payment data is included. Delete the stored bytes
    /// once the challenge was answered: see the module documentation for
    /// stale copies and for the durability of a continuation.
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Tan(challenge) => tan_bytes(&challenge.inner),
            Self::Decoupled(challenge) => decoupled_bytes(&challenge.inner),
            Self::Payee(challenge) => payee_bytes(&challenge.inner),
        }
    }

    /// Loads a persisted challenge of the operation `O`.
    ///
    /// `bytes` is treated as untrusted input. A challenge of another
    /// operation is refused with [`StateError::WrongKind`]; use
    /// [`AnyChallenge`] when the operation is not statically known. For
    /// `op::Custom` the request segment and its version are part of
    /// the kind.
    ///
    /// # Errors
    ///
    /// [`StateError`] if the bytes are not a stored challenge of this operation (for example
    /// [`StateError::WrongKind`]), of an unknown format version, or damaged.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        let (suspended, prompt) = load(bytes)?;
        if suspended.kind != O::KIND || suspended.segment != O::SEGMENT {
            return Err(StateError::WrongKind);
        }
        Ok(match prompt {
            StoredPrompt::Tan(prompt) => Self::tan(suspended, prompt),
            StoredPrompt::Decoupled(prompt) => Self::decoupled(suspended, prompt),
            StoredPrompt::Payee(check) => Self::payee(suspended, check),
        })
    }
}

impl crate::sca::Pending {
    /// The persisted form of the challenge.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Tan(inner) => tan_bytes(inner),
            Self::Decoupled(inner) => decoupled_bytes(inner),
            Self::Payee(inner) => payee_bytes(inner),
        }
    }
}

/// The sections of a persisted challenge, each read once.
#[derive(Default)]
struct Loaded {
    kind: Option<OperationKind>,
    segment: Option<(SegmentId, u16)>,
    reference: Option<OrderRef>,
    acts_on: Option<String>,
    dialog: Option<Dialog<Authenticated>>,
    next: Option<Next>,
    prompt: Option<StoredPrompt>,
    payee: Option<super::PayeeCheck>,
    alone: bool,
}

/// Reads a persisted challenge of any operation. A payee challenge goes on
/// with a resubmission, every other one with a continuation.
fn load(bytes: &[u8]) -> Result<(Suspended, StoredPrompt), StateError> {
    let mut loaded = Loaded::default();
    for section in persist::decode(persist::Kind::Challenge, bytes)? {
        let bytes = section.bytes.as_slice();
        let named = |name: &'static str| move |error: StateError| error.in_section(name);
        match section.tag {
            SECTION_KIND => set(&mut loaded.kind, read_kind(bytes).map_err(named("operation"))?),
            SECTION_SEGMENT => set(&mut loaded.segment, read_segment(bytes).map_err(named("request segment"))?),
            SECTION_REFERENCE => set(&mut loaded.reference, read_reference(bytes).map_err(named("reference"))?),
            SECTION_ACTS_ON => set(&mut loaded.acts_on, read_order_id(bytes).map_err(named("order id"))?),
            SECTION_DIALOG => {
                set(&mut loaded.dialog, Dialog::<Authenticated>::from_bytes(bytes).map_err(named("dialog"))?)
            }
            SECTION_CONTINUATION => {
                let continuation = Continuation::from_bytes(bytes).map_err(named("continuation"))?;
                set(&mut loaded.next, Next::Answer(continuation))
            }
            SECTION_RESUBMISSION => {
                let resubmission = Resubmission::from_bytes(bytes).map_err(named("payee check resubmission"))?;
                set(&mut loaded.next, Next::Payee(resubmission))
            }
            SECTION_PROMPT => set(&mut loaded.prompt, read_prompt(bytes).map_err(named("prompt"))?),
            SECTION_PAYEE => set(&mut loaded.payee, read_check(bytes).map_err(named("payee check"))?),
            SECTION_ALONE if bytes.is_empty() && !loaded.alone => {
                loaded.alone = true;
                Ok(())
            }
            SECTION_ALONE => Err(StateError::Corrupt),
            _ => Ok(()),
        }?;
    }
    let corrupt = || StateError::Corrupt;
    let (next, prompt) = (loaded.next.ok_or_else(corrupt)?, loaded.prompt.ok_or_else(corrupt)?);
    let kind = loaded.kind.ok_or_else(corrupt)?;
    let payee_prompt = matches!(prompt, StoredPrompt::Payee(_));
    let custom = kind == OperationKind::Custom;
    if payee_prompt != matches!(next, Next::Payee(_)) || custom != loaded.segment.is_some() {
        return Err(StateError::Corrupt);
    }
    let suspended = Suspended {
        kind,
        segment: loaded.segment,
        dialog: loaded.dialog.ok_or_else(corrupt)?,
        next,
        reference: loaded.reference,
        acts_on: loaded.acts_on,
        payee: loaded.payee,
        alone: loaded.alone,
        not_sent: None,
    };
    Ok((suspended, prompt))
}

/// Fills a section's slot once; a second occurrence is corrupt.
fn set<T>(slot: &mut Option<T>, value: T) -> Result<(), StateError> {
    if slot.replace(value).is_some() { Err(StateError::Corrupt) } else { Ok(()) }
}

fn read_kind(bytes: &[u8]) -> Result<OperationKind, StateError> {
    match bytes {
        [code] => OperationKind::from_code(*code).ok_or(StateError::Corrupt),
        _ => Err(StateError::Corrupt),
    }
}

/// The request segment of a custom operation, `ID:version`.
fn read_segment(bytes: &[u8]) -> Result<(SegmentId, u16), StateError> {
    let text = std::str::from_utf8(bytes).map_err(|_| StateError::Corrupt)?;
    let (id, version) = text.split_once(':').ok_or(StateError::Corrupt)?;
    let canonical = !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) && !version.starts_with('0');
    let version = version.parse().ok().filter(|_| canonical).ok_or(StateError::Corrupt)?;
    Ok((SegmentId::new(id).map_err(|_| StateError::Corrupt)?, version))
}

/// The bank's id of an order: text of the length of "Auftragsidentifikation"
/// (`an ..99` [Messages D]), not empty.
fn read_order_id(bytes: &[u8]) -> Result<String, StateError> {
    let text = std::str::from_utf8(bytes).map_err(|_| StateError::Corrupt)?;
    let length = text.chars().count();
    if (1..=99).contains(&length) { Ok(text.to_owned()) } else { Err(StateError::Corrupt) }
}

fn read_reference(bytes: &[u8]) -> Result<OrderRef, StateError> {
    let text = std::str::from_utf8(bytes).map_err(|_| StateError::Corrupt)?;
    OrderRef::new(text).map_err(|_| StateError::Corrupt)
}

/// The persisted form of a TAN challenge.
pub(in crate::sca) fn tan_bytes(inner: &TanInner) -> Vec<u8> {
    inner.suspended.to_sections(tan_prompt(&inner.prompt))
}

/// The persisted form of a decoupled challenge.
pub(in crate::sca) fn decoupled_bytes(inner: &DecoupledInner) -> Vec<u8> {
    inner.suspended.to_sections(decoupled_prompt(&inner.prompt))
}

/// The persisted form of a payee challenge: the result to show, and the
/// order to resubmit.
pub(in crate::sca) fn payee_bytes(inner: &PayeeInner) -> Vec<u8> {
    inner.suspended.to_sections(payee_prompt(&inner.check))
}

/// A persisted challenge whose operation is not statically known.
///
/// For applications that keep the challenges of several kinds of operation
/// in one place: load, look at [`AnyChallenge::kind`], then
/// [`AnyChallenge::downcast`].
#[derive(Clone, PartialEq, Eq)]
pub struct AnyChallenge {
    kind: OperationKind,
    bytes: Vec<u8>,
}

impl fmt::Debug for AnyChallenge {
    /// The bytes hold the order: only their size is printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnyChallenge").field("kind", &self.kind).field("len", &self.bytes.len()).finish()
    }
}

impl AnyChallenge {
    /// A persisted challenge whose kind is known from where it was stored.
    pub(crate) fn from_parts(kind: OperationKind, bytes: Vec<u8>) -> Self {
        Self { kind, bytes }
    }

    /// The persisted form, as [`Challenge::to_bytes`] wrote it.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Loads a persisted challenge of any operation. The bytes are checked
    /// completely, as [`Challenge::from_bytes`] would.
    ///
    /// # Errors
    ///
    /// [`StateError`] if the bytes are not a stored challenge, are of an unknown format version, or
    /// are damaged.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, StateError> {
        let (suspended, _) = load(bytes)?;
        Ok(Self { kind: suspended.kind, bytes: bytes.to_vec() })
    }

    /// The kind of operation the challenge suspends.
    pub fn kind(&self) -> OperationKind {
        self.kind
    }

    /// The application's own reference of the suspended order, as
    /// [`Challenge::reference`] reports it, without loading the challenge.
    pub fn reference(&self) -> Option<OrderRef> {
        let sections = persist::decode(persist::Kind::Challenge, &self.bytes).ok()?;
        let section = sections.iter().find(|section| section.tag == SECTION_REFERENCE)?;
        read_reference(&section.bytes).ok()
    }

    /// Until when the bank accepts the answer, as the prompt says
    /// ([`TanPrompt::valid_until`](crate::sca::TanPrompt::valid_until)),
    /// without loading the challenge as its operation: after a restart, to
    /// decide whether answering it still makes sense. `None` for a payee
    /// challenge and when the bank named no time.
    pub fn valid_until(&self) -> Option<crate::types::Timestamp> {
        match load(&self.bytes).ok()?.1 {
            StoredPrompt::Tan(prompt) => prompt.valid_until,
            StoredPrompt::Decoupled(prompt) => prompt.valid_until,
            StoredPrompt::Payee(_) => None,
        }
    }

    /// The order that discarding this challenge leaves in doubt: that of a
    /// decoupled approval, which the user may have given on the other
    /// device ([`Suspended::approval_in_doubt`]). A TAN or payee challenge
    /// in the record was never answered (its answer takes it out of the
    /// record before it is sent), so its order was not authorised.
    pub(crate) fn approval_in_doubt(&self) -> Option<crate::dialog::OrderIntent> {
        let (suspended, prompt) = load(&self.bytes).ok()?;
        match prompt {
            StoredPrompt::Decoupled(_) => suspended.approval_in_doubt(),
            StoredPrompt::Tan(_) | StoredPrompt::Payee(_) => None,
        }
    }

    /// The typed challenge, if it suspends an operation of type `O`;
    /// otherwise `self` is handed back.
    ///
    /// # Errors
    ///
    /// The challenge itself, unchanged, if it belongs to another operation.
    pub fn downcast<O: Operation>(self) -> Result<Challenge<O>, Self> {
        if O::KIND != self.kind {
            return Err(self);
        }
        Challenge::from_bytes(&self.bytes).map_err(|_| self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::Login;
    use crate::setup::{Product, Setup};
    use crate::types::{BankCode, DialogId, ProductId, UserId};
    use crate::v3::segment::Segment;
    use crate::v3::segment::business::balance::HksalV7;

    fn setup() -> Setup {
        Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
            .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
            .build()
            .unwrap()
    }

    fn challenge() -> Challenge<Login> {
        let dialog = Dialog::for_test(&setup(), DialogId::new("D1").unwrap());
        Challenge::tan_for_test(dialog).referring_for_test("order-7")
    }

    #[test]
    fn a_challenge_round_trips_with_prompt_dialog_and_reference() {
        let bytes = challenge().to_bytes();
        let loaded = Challenge::<Login>::from_bytes(&bytes).unwrap();
        assert_eq!(loaded.to_bytes(), bytes);
        let Challenge::Tan(tan) = &loaded else { panic!("a TAN challenge") };
        assert_eq!(tan.prompt().text(), "TAN für Anmeldung");
        assert_eq!(loaded.dialog().as_str(), "D1");
        assert_eq!(loaded.reference().map(OrderRef::as_str), Some("order-7"));
        assert!(loaded.suspended().dialog.belongs_to(&setup()));
    }

    #[test]
    fn any_challenge_names_kind_and_reference_and_downcasts() {
        let any = AnyChallenge::from_bytes(&challenge().to_bytes()).unwrap();
        assert_eq!(any.kind(), OperationKind::Login);
        assert_eq!(any.reference().as_ref().map(OrderRef::as_str), Some("order-7"));
        assert!(any.downcast::<Login>().is_ok());
    }

    #[test]
    fn a_damaged_challenge_is_refused_whole() {
        let bytes = challenge().to_bytes();
        for len in [7, bytes.len() / 2, bytes.len() - 1] {
            assert!(Challenge::<Login>::from_bytes(&bytes[..len]).is_err(), "cut at {len}");
        }
        let missing = persist::encode(persist::Kind::Challenge, &[Section { tag: SECTION_KIND, bytes: vec![1] }]);
        assert_eq!(Challenge::<Login>::from_bytes(&missing).unwrap_err(), StateError::Corrupt);
    }

    #[test]
    fn a_damaged_section_is_named() {
        // The error says which part of the challenge failed.
        let sections = persist::decode(persist::Kind::Challenge, &challenge().to_bytes()).unwrap();
        // Well-framed, but without the content the section must hold.
        let empty = persist::Fields::new().finish();
        for (tag, section) in [(SECTION_DIALOG, "dialog"), (SECTION_PROMPT, "prompt"), (SECTION_KIND, "operation")] {
            let damaged: Vec<_> = sections
                .iter()
                .map(|kept| Section {
                    tag: kept.tag,
                    bytes: if kept.tag == tag { empty.clone() } else { kept.bytes.clone() },
                })
                .collect();
            let bytes = persist::encode(persist::Kind::Challenge, &damaged);
            assert_eq!(AnyChallenge::from_bytes(&bytes).unwrap_err(), StateError::CorruptSection { section }, "{tag}");
        }
    }

    #[test]
    fn a_request_segment_belongs_to_custom_challenges_only() {
        let mut login = challenge();
        login.suspended_mut().segment = Some((HksalV7::ID, 7));
        assert_eq!(Challenge::<Login>::from_bytes(&login.to_bytes()).unwrap_err(), StateError::Corrupt);
    }

    #[test]
    fn only_a_canonical_request_segment_is_read() {
        assert_eq!(read_segment(b"HKSAL:7"), Ok((HksalV7::ID, 7)));
        for damaged in ["HKSAL:07", "HKSAL:", "HKSAL:+7", "HKSAL:70000", "hksal:7", "HKSAL7", ":7"] {
            assert_eq!(read_segment(damaged.as_bytes()), Err(StateError::Corrupt), "{damaged}");
        }
    }
}
