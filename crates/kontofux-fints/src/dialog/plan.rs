//! The engine's interface to an operation: what it sends ([`Plan`], built
//! with a [`PlanCx`]) and how it reads its result ([`AnswerCx`]).
//!
//! These types are public only nominally: they live in a private module, so
//! the hidden methods of [`Operation`](super::Operation) that use them can be
//! implemented and called inside this crate only. A business transaction
//! plugs into the engine by implementing those two methods in its module
//! under [`crate::op`]; the engine does the rest (versions of the dialog's
//! own segments, `HKTAN`, security, numbering, return codes, strong customer
//! authentication).

use super::Operation;
use super::vop::VopRequest;
use crate::compat::{Conformance, Deviation, DeviationKind, Deviations, Location, Profile};
use crate::error::{Error, NotOffered, ProtocolError};
use crate::feedback::{Diagnostic, Feedback, FeedbackSet, Incomplete, Rejection, ReturnCode, Scope};
use crate::sca::PayeeCheck;
use crate::state::{AccessState, Account, Changes, Permission};
use crate::types::{AccountRef, DialogId, SegmentId};
use crate::v3::message::{Incoming, MessageError};
use crate::v3::segment::admin::HirmsV2;
use crate::v3::segment::pintan::Hitan;
use crate::v3::segment::{DecodeCx, EncodeError, Family, Segment, codec};
use crate::v3::wire::{RawSegment, SegmentBuf, Writer};

use super::answer::{Continuation, continuation, unreadable};

/// One segment of a plan, written at the number the engine gives it.
///
/// A part writes itself into the message's [`Writer`], which erases every
/// buffer it leaves behind: a body can hold a new PIN (`HKPAE`), a TAN or
/// an activation code, so no plain `Vec` is on that path.
pub trait Part: Send + Sync {
    /// Appends the segment in canonical form with head
    /// `id:number:version`.
    fn write(&self, writer: &mut Writer, number: u16) -> Result<(), EncodeError>;
}

impl<S: Segment + Send + Sync> Part for S {
    fn write(&self, writer: &mut Writer, number: u16) -> Result<(), EncodeError> {
        codec::write(writer, self, number, None)
    }
}

/// What an operation sends.
pub struct Plan {
    pub(crate) parts: Vec<Box<dyn Part>>,
    /// The segment a strong customer authentication of this request refers
    /// to: "Segmentkennung" of `HKTAN` process 4 (PINTAN B.5.1).
    pub(crate) authorised: SegmentId,
    /// Set for a request that submits an order: by the engine, from
    /// [`OperationKind::is_order`](super::OperationKind::is_order) ([`plan_of`]).
    pub(crate) order: bool,
    /// The order waives the Verification of Payee (`HKVOO`, [VOP C.10.7.2]).
    pub(crate) payee_opt_out: bool,
    /// What the engine sends for the Verification of Payee of the order:
    /// decided by the engine from the bank parameter data, not by the
    /// operation.
    pub(crate) vop: Option<VopRequest>,
    /// The bank's id of the order the request acts on (a change or a
    /// cancellation), kept for the operation's result across a challenge
    /// ([`AnswerCx::acted_on`]).
    pub(crate) acts_on: Option<String>,
    /// The request must not need the user ([`Plan::unattended`]).
    pub(crate) unattended: bool,
}

impl Plan {
    /// A plan without segments yet, whose authentication refers to
    /// `authorised`.
    pub(crate) fn new(authorised: SegmentId) -> Self {
        Self {
            parts: Vec::new(),
            authorised,
            order: false,
            payee_opt_out: false,
            vop: None,
            acts_on: None,
            unattended: false,
        }
    }

    /// Appends a segment.
    #[must_use]
    pub(crate) fn segment<S: Segment + Send + Sync + 'static>(mut self, segment: S) -> Self {
        self.parts.push(Box::new(segment));
        self
    }

    /// Waives the Verification of Payee of the order: the engine sends
    /// `HKVOO` instead of `HKVPP` [VOP C.10.7.2].
    #[must_use]
    pub(crate) fn without_payee_check(mut self) -> Self {
        self.payee_opt_out = true;
        self
    }

    /// Names the bank's id of the order the request acts on, for a result
    /// that must name it although the bank's answer does not (a
    /// cancellation answered without a data segment). The engine keeps it
    /// with the request and its challenge.
    #[must_use]
    pub(crate) fn acting_on(mut self, order_id: &str) -> Self {
        self.acts_on = Some(order_id.to_owned());
        self
    }

    /// A request that must never make the bank ask the user for a TAN or an
    /// approval. Only a request with `HKTAN` can (PINTAN B.4.2.1.1), so it
    /// is refused before sending where it would carry one
    /// ([`NotOffered::AuthenticationRequired`]), and not sent again with one
    /// where the bank demands strong authentication against its `HIPINS`
    /// (9075, [`super::again`]).
    #[must_use]
    pub(crate) fn unattended(mut self, unattended: bool) -> Self {
        self.unattended = unattended;
        self
    }
}

/// The plan of `op`, marked as an order exactly when its kind is one
/// ([`OperationKind::is_order`](super::OperationKind::is_order)): the
/// operations do not decide that themselves.
pub(crate) fn plan_of<O: Operation>(op: &O, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    let mut plan = op.plan(cx)?;
    plan.order = O::KIND.is_order();
    Ok(plan)
}

/// What an operation may look at while it plans its request.
pub struct PlanCx<'a> {
    pub(crate) state: &'a AccessState,
    pub(crate) profile: &'a Profile,
    /// The dialog the request goes into and the number of its last
    /// answered message; `None` for a request that opens a dialog.
    pub(crate) answered: Option<(&'a DialogId, u16)>,
}

impl PlanCx<'_> {
    /// The access state: parameter data and choices.
    pub(crate) fn state(&self) -> &AccessState {
        self.state
    }

    /// The version of `F` to send: the highest one the bank offers, this
    /// crate implements and no quirk rules out (docs/ARCHITECTURE.md §5.3).
    /// [`NotOffered::Transaction`] if there is none.
    ///
    /// A version whose parameters demand more than one signature ("Anzahl
    /// Signaturen mindestens" [Formals D.6]) is refused too: PIN/TAN signs
    /// once.
    pub(crate) fn version<F: Family>(&self) -> Result<u16, Error> {
        let bank = self.state.bank();
        let version = bank
            .and_then(|bank| bank.catalog().best::<F>(self.profile))
            .ok_or(Error::NotOffered(NotOffered::Transaction { segment: F::ID }))?;
        if bank.and_then(|bank| bank.min_signatures(F::ID, version)).is_some_and(|signatures| signatures > 1) {
            let what = "a transaction that needs more than one signature";
            return Err(Error::NotOffered(NotOffered::NotAllowed { segment: F::ID, what }));
        }
        Ok(version)
    }

    /// The account of the user parameter data that `account` names.
    pub(crate) fn account(&self, account: &AccountRef) -> Option<&Account> {
        user_account(self.state, account)
    }

    /// The bank's parameter segment `P` of a transaction, if it sent one
    /// (Formals D.6).
    pub(crate) fn parameters<P: Segment>(&self) -> Option<P> {
        self.state.bank().and_then(|bank| bank.catalog().parameters::<P>().ok().flatten())
    }

    /// Refuses the request segment `S` unless the bank offers it in the
    /// version of `S` ([`NotOffered::Transaction`]): for a transaction of
    /// one implemented version.
    pub(crate) fn offered<S: Segment>(&self) -> Result<(), Error> {
        let offered = self.state.bank().is_some_and(|bank| bank.catalog().versions(S::ID).any(|v| v == S::VERSION));
        if offered { Ok(()) } else { Err(Error::NotOffered(NotOffered::Transaction { segment: S::ID })) }
    }

    /// The dialog the request goes into and the number of the bank message
    /// that answered its last request: what a request that refers to "die
    /// unmittelbar vorangegangene Kreditinstitutsantwortnachricht"
    /// [Messages C.9.4] is checked against. `None` for a request that opens
    /// a dialog.
    pub(crate) fn last_answer(&self) -> Option<(&DialogId, u16)> {
        self.answered
    }

    /// Refuses `segment` for `account` if the user parameter data rule it
    /// out ([`NotOffered::NotPermitted`]): they do not list it and say that
    /// what they leave out is not allowed ("UPD-Verwendung" 0, Formals
    /// E.2). An account the UPD do not list, and a transaction they leave
    /// open, is not checked: the bank decides.
    pub(crate) fn permitted(&self, account: &AccountRef, segment: SegmentId) -> Result<(), Error> {
        match self.account(account).map(|known| known.permission(segment)) {
            Some(Permission::NotPermitted) => Err(Error::NotOffered(NotOffered::NotPermitted { segment })),
            _ => Ok(()),
        }
    }

    /// Refuses `segment` if the user parameter data rule it out for the
    /// user as a whole ([`NotOffered::NotPermitted`]): for a transaction
    /// that belongs to no account
    /// ([`UserParameters::permission`](crate::state::UserParameters::permission)).
    pub(crate) fn permitted_to_user(&self, segment: SegmentId) -> Result<(), Error> {
        match self.state.user().map(|user| user.permission(segment)) {
            Some(Permission::NotPermitted) => Err(Error::NotOffered(NotOffered::NotPermitted { segment })),
            _ => Ok(()),
        }
    }
}

/// The account of the user parameter data that `account` names: by IBAN
/// where both name one, otherwise by the whole national form (account
/// number, subaccount feature and, where both name it, bank). Sub-accounts
/// share a number and `HIUPD` may omit the IBAN (Formals E.3), so the
/// number alone does not identify an account; several candidates are no
/// match.
fn user_account<'s>(state: &'s AccessState, account: &AccountRef) -> Option<&'s Account> {
    matching(state.user()?.accounts(), account)
}

/// The one account of `accounts` that `account` names (see
/// [`user_account`]).
fn matching<'s>(accounts: &'s [Account], account: &AccountRef) -> Option<&'s Account> {
    if let Some(iban) = account.iban() {
        let by_iban = accounts.iter().filter(|known| known.reference().iban() == Some(iban));
        if let Some(found) = only(by_iban) {
            return Some(found);
        }
    }
    let number = account.number()?;
    let same_national = |known: &&Account| {
        let known = known.reference();
        let iban_agrees = match (account.iban(), known.iban()) {
            (Some(asked), Some(known)) => asked == known,
            _ => true,
        };
        let bank_agrees = match (account.bank(), known.bank()) {
            (Some(asked), Some(known)) => asked == known,
            _ => true,
        };
        iban_agrees && bank_agrees && known.number() == Some(number) && known.subaccount() == account.subaccount()
    };
    only(accounts.iter().filter(same_national))
}

/// The one item of `items`; `None` if there is none or more than one.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}

/// The bank's answer as an operation reads its result from it.
pub struct AnswerCx<'a, 'm> {
    pub(crate) incoming: &'a Incoming<'m>,
    /// Every return code of the answer.
    pub(crate) feedback: &'a FeedbackSet,
    /// The access state as the answer left it.
    pub(crate) state: &'a AccessState,
    pub(crate) deviations: &'a mut Deviations,
    /// What the operation found incomplete ([`Diagnostic::Incomplete`]).
    pub(crate) diagnostics: &'a mut Vec<Diagnostic>,
    pub(crate) conformance: Conformance,
    /// The numbers of the request segments whose answers belong to the
    /// operation: its own segments, or the `HKTAN` that authorised it
    /// (the answer to process 2 or S refers to that `HKTAN`).
    pub(crate) refers_to: &'a [u16],
    pub(crate) changes: Changes,
    pub(crate) method_selected: bool,
    /// The Verification of Payee result that belongs to the order.
    pub(crate) payee: Option<PayeeCheck>,
    /// The order the request acted on ([`Plan::acting_on`]).
    pub(crate) acts_on: Option<String>,
    /// The dialog of the answer.
    pub(crate) dialog: &'a DialogId,
    /// The number of the answer: that of the request it answers (Formals
    /// B.5.2).
    pub(crate) message: u16,
}

impl AnswerCx<'_, '_> {
    /// Every segment of type `S` that answers one of the operation's request
    /// segments, in message order.
    ///
    /// A request carries one business transaction, so a data segment of
    /// the type it asks for that refers to no segment is its answer too
    /// (HypoVereinsbank sends `HICAZ` so after the TAN, phpFinTS #572), with
    /// [`DeviationKind::MissingReferenceSegment`]. So is one that refers to
    /// another segment (the `HKTAN` of an earlier message), where no segment
    /// of the type refers to the request: taken with the same deviation,
    /// never skipped silently. Entries of a list left out as unreadable
    /// ([`DeviationKind::UnreadableEntry`]) make the result
    /// [`Incomplete::EntriesLeftOut`].
    pub(crate) fn responses<S: Segment>(&mut self) -> Result<Vec<S>, Error> {
        let mut found = Vec::new();
        let mut cx = DecodeCx::new(self.conformance, self.deviations);
        let failed = |error| unreadable(MessageError::Segment(error));
        let ours = |reference: Option<u16>| reference.is_none_or(|number| self.refers_to.contains(&number));
        let of_type = |segment: &RawSegment<'_, '_>| segment.head().id == S::ID && segment.head().version == S::VERSION;
        let foreign_only = !self.incoming.segments().any(|segment| of_type(&segment) && ours(segment.head().reference));
        for segment in self.incoming.segments() {
            let head = segment.head();
            if !of_type(&segment) || (!foreign_only && !ours(head.reference)) {
                continue;
            }
            if head.reference.is_none_or(|number| !self.refers_to.contains(&number)) {
                let location = Location::segment(head.id, head.number);
                cx.deviation(Deviation::new(DeviationKind::MissingReferenceSegment, location)).map_err(failed)?;
            }
            let before = cx.mark();
            found.push(S::decode(&segment, &mut cx).map_err(failed)?);
            let skipped = cx.since(before).iter().filter(|seen| seen.kind() == DeviationKind::UnreadableEntry).count();
            if skipped > 0 {
                self.diagnostics.push(Diagnostic::Incomplete(Incomplete::left_out(S::ID, skipped)));
            }
        }
        Ok(found)
    }

    /// Whether the bank says there are no entries: 3010 "Nicht verfügbar"
    /// [Codes B.3] for one of the operation's segments or for the message.
    pub(crate) fn says_no_entries(&self) -> bool {
        self.feedback.iter().any(|item| {
            item.code() == ReturnCode::NO_ENTRIES
                && match item.scope() {
                    Scope::Message => true,
                    Scope::Segment { number } => self.refers_to.contains(&number),
                }
        })
    }

    /// Refuses an answer that carries no list where it should: "none there"
    /// is a fact the bank has to state with 3010, so an answer with neither
    /// the segment `id` (in the version asked for) nor that code is
    /// [`ProtocolError::MissingSegment`], never an empty list. For an answer
    /// that gave no `id` to read.
    pub(crate) fn states_none(&self, id: SegmentId) -> Result<(), Error> {
        match self.says_no_entries() && !self.carries(id) {
            true => Ok(()),
            false => Err(Error::Protocol(ProtocolError::MissingSegment(id))),
        }
    }

    /// Whether the answer carries a segment with `id`, in any version.
    pub(crate) fn carries(&self, id: SegmentId) -> bool {
        self.incoming.segments().any(|segment| segment.head().id == id)
    }

    /// The entries of the lists in the segments `S`, converted; an entry the
    /// library cannot represent is left out and counted
    /// ([`Incomplete::EntriesLeftOut`]).
    pub(crate) fn listed<S: Segment, T>(&mut self, convert: impl Fn(S) -> Option<T>) -> Result<Vec<T>, Error> {
        let (converted, left_out): (Vec<_>, Vec<_>) =
            self.responses::<S>()?.into_iter().map(convert).partition(Option::is_some);
        self.left_out(S::ID, left_out.len());
        Ok(converted.into_iter().flatten().collect())
    }

    /// Records that `count` entries of `segment` were left out.
    pub(crate) fn left_out(&mut self, segment: SegmentId, count: usize) {
        if count > 0 {
            self.diagnostics.push(Diagnostic::Incomplete(Incomplete::left_out(segment, count)));
        }
    }

    /// Records the segments with `id` that came in none of the versions
    /// `read`: each lists one entry the library cannot read, so the list is
    /// not all the bank sent, and an empty one is not "none there".
    pub(crate) fn left_out_versions(&mut self, id: SegmentId, read: &[u16]) {
        let unread = |segment: &RawSegment<'_, '_>| segment.head().id == id && !read.contains(&segment.head().version);
        let count = self.incoming.segments().filter(unread).count();
        self.left_out(id, count);
    }

    /// Refuses an answer without a segment `id`, in any version, that does
    /// not say that there is none: the bank states it with 3010 or with a
    /// success code ([`FeedbackSet::lists_none`]); one with only a warning
    /// (an approval is open, there is more) is no empty list. An
    /// [`Error::Rejected`] with the bank's codes and not a broken answer:
    /// the dialog stays open. A page the bank cut (3040) goes on or is
    /// incomplete as any other.
    pub(crate) fn lists_none(&self, id: SegmentId) -> Result<(), Error> {
        let cut = continuation(self.feedback, self.refers_to) != Continuation::None;
        if self.carries(id) || cut || self.says_no_entries() || self.feedback.lists_none(self.refers_to) {
            return Ok(());
        }
        Err(Error::Rejected(Rejection::new(self.feedback.clone(), self.deviations.as_slice().to_vec())))
    }

    /// Records, where the bank says that its answer is not all there is
    /// ([`FeedbackSet::says_not_all`]) and gives no point to continue from,
    /// that the list is cut: [`Incomplete::CutWithoutContinuation`]. Not
    /// where it lists nothing and says 3010, that there is none.
    pub(crate) fn listed_in_part(&mut self, id: SegmentId) {
        let none = !self.carries(id) && self.says_no_entries();
        let goes_on = continuation(self.feedback, self.refers_to) != Continuation::None;
        if self.feedback.says_not_all(self.refers_to) && !goes_on && !none {
            self.diagnostics.push(Diagnostic::Incomplete(Incomplete::CutWithoutContinuation));
        }
    }

    /// Records, where the bank says that more follows (3040), that no request
    /// continues this answer: the reply is
    /// [`Incomplete::CutWithoutContinuation`] and names no touchdown point.
    pub(crate) fn cannot_continue(&mut self) {
        if continuation(self.feedback, self.refers_to) != Continuation::None {
            self.diagnostics.push(Diagnostic::Incomplete(Incomplete::CutWithoutContinuation));
        }
    }

    /// Every segment that answers one of the operation's request segments,
    /// as received, in message order: without the return codes (`HIRMS`)
    /// and the TAN response (`HITAN`), which the engine reads itself.
    pub(crate) fn raw_responses(&self) -> Vec<SegmentBuf> {
        let engine_reads = [HirmsV2::ID, Hitan::ID];
        self.incoming
            .segments()
            .filter(|segment| {
                let head = segment.head();
                let ours = head.reference.is_some_and(|number| self.refers_to.contains(&number));
                ours && !engine_reads.contains(&head.id)
            })
            .map(|segment| segment.to_owned_segment())
            .collect()
    }

    /// The return code `code` for one of the operation's request segments
    /// (Formals B.7.5.2), with its parameters: for example the processing
    /// reference of 3070 [Messages C.10.2.1].
    pub(crate) fn code(&self, code: ReturnCode) -> Option<&Feedback> {
        self.feedback.iter().find(|feedback| {
            feedback.code() == code
                && matches!(feedback.scope(), Scope::Segment { number } if self.refers_to.contains(&number))
        })
    }

    /// The account of the user parameter data that `account` names.
    pub(crate) fn user_account(&self, account: &AccountRef) -> Option<&Account> {
        user_account(self.state, account)
    }

    /// What the answer changed in the access state.
    pub(crate) fn changes(&self) -> Changes {
        self.changes
    }

    /// The Verification of Payee result that belongs to the order, if a
    /// check took place [VOP C.10.7.1.1].
    pub(crate) fn payee(&self) -> Option<PayeeCheck> {
        self.payee.clone()
    }

    /// The bank's id of the order the request acted on, as the plan named
    /// it ([`Plan::acting_on`]).
    pub(crate) fn acted_on(&self) -> Option<&str> {
        self.acts_on.as_deref()
    }

    /// The dialog of the answer and its message number: what a later
    /// request that refers to this answer names (an acknowledgement of
    /// receipt, [Messages C.9.4]).
    pub(crate) fn answer_position(&self) -> (&DialogId, u16) {
        (self.dialog, self.message)
    }

    /// The bank's parameter segment `P` of a transaction, if it sent one.
    pub(crate) fn parameters<P: Segment>(&self) -> Option<P> {
        self.state.bank().and_then(|bank| bank.catalog().parameters::<P>().ok().flatten())
    }

    /// The error for a response segment whose `field` the operation cannot
    /// read (an encoding the segment declares, such as base64, that does
    /// not hold): an unreadable answer, in doubt for an order.
    pub(crate) fn malformed(&self, field: &'static str) -> Error {
        unreadable(MessageError::Segment(crate::v3::segment::SegmentError::malformed(field)))
    }

    /// Whether the engine selected the only allowed TAN method on this
    /// answer.
    pub(crate) fn method_selected(&self) -> bool {
        self.method_selected
    }
}

#[cfg(test)]
mod tests;
