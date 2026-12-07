//! An order in doubt: why, and what the answer said.

use std::fmt;

use super::IntentId;
use crate::compat::Deviation;
use crate::dialog::OrderIntent;
use crate::error::{DialogFate, Error};
use crate::feedback::FeedbackSet;
use crate::security::SecurityError;
use crate::types::OrderRef;

/// Why an order is in doubt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DoubtReason {
    /// The message with the order may have reached the bank, and no answer
    /// arrived: the transport failed after sending.
    NoAnswer,
    /// An answer arrived but cannot be read or bound to the request: not a
    /// FinTS message, beyond a limit, a broken envelope, another dialog or
    /// message number, a segment that cannot be decoded.
    UnreadableAnswer,
    /// The answer is readable, but its return codes leave the order's fate
    /// open: 9000 "Status indifferent", 9050 without a code for the order,
    /// or no code that accepts it [Formals B.7.5.2].
    AnswerOpen,
    /// The status request of a decoupled approval failed or was refused:
    /// the approval happens on the other device, not in that message, so
    /// the refusal proves nothing about the order [PINTAN B.4.2.2].
    StatusUnknown,
    /// A pending decoupled approval of the order was given up: cancelled,
    /// discarded, replaced by the next challenge, or unreadable when the
    /// record was loaded. The user may have approved it on the other device
    /// all the same, and whether a bank then executes the order without a
    /// status request is not known (PINTAN B.4.2.2).
    ChallengeDropped,
    /// The call was interrupted while the message with the order was in
    /// flight or about to be sent: a dropped future, a crash, the end of
    /// the process, or a cancellation ([`crate::cancel`]). What the record says about an order before its answer
    /// arrived.
    Interrupted,
}

impl DoubtReason {
    const CODES: [(Self, u8); 6] = [
        (Self::NoAnswer, 1),
        (Self::UnreadableAnswer, 2),
        (Self::AnswerOpen, 3),
        (Self::StatusUnknown, 4),
        (Self::ChallengeDropped, 5),
        (Self::Interrupted, 6),
    ];

    /// The number that stands for the reason in the record.
    pub(crate) fn code(self) -> u8 {
        Self::CODES.iter().find(|(reason, _)| *reason == self).map_or(0, |(_, code)| *code)
    }

    /// The reason a number in the record stands for.
    pub(crate) fn from_code(code: u8) -> Option<Self> {
        Self::CODES.iter().find(|(_, known)| *known == code).map(|(reason, _)| *reason)
    }
}

/// An order that may or may not have been executed ([`Error::InDoubt`]).
///
/// Carries why, every return code of the answer if one arrived, and the
/// error that caused the doubt ([`InDoubt::cause`], also as
/// [`std::error::Error::source`]).
#[derive(Debug)]
pub struct InDoubt(Box<Doubt>);

/// What an [`InDoubt`] holds, boxed: the error type stays small.
#[derive(Debug)]
struct Doubt {
    reason: DoubtReason,
    feedback: Option<FeedbackSet>,
    deviations: Vec<Deviation>,
    cause: Option<Box<Error>>,
    /// A refusal of the credentials that came with the doubt but did not
    /// cause it: the login of a new dialog for a repeated status request.
    refusal: Option<Box<Error>>,
    security_hint: Option<SecurityError>,
    reference: Option<OrderRef>,
    intent: Option<IntentId>,
    /// Nothing was sent and the dialog stays open: a cancelled approval.
    dialog_kept: bool,
}

impl InDoubt {
    /// An order in doubt for `reason`, nothing else known yet.
    pub(crate) fn new(reason: DoubtReason) -> Self {
        Self(Box::new(Doubt {
            reason,
            feedback: None,
            deviations: Vec::new(),
            cause: None,
            refusal: None,
            security_hint: None,
            reference: None,
            intent: None,
            dialog_kept: false,
        }))
    }

    /// The decoupled approval of `order` was cancelled: nothing was sent,
    /// but the user may have approved it on the other device [PINTAN
    /// B.4.2.2] ([`DoubtReason::ChallengeDropped`]).
    /// `dialog_kept` says whether its dialog stays open.
    pub(crate) fn approval_dropped(order: &OrderIntent, dialog_kept: bool) -> Self {
        let mut doubt = Self::new(DoubtReason::ChallengeDropped).with_reference(order.reference().cloned());
        doubt.0.dialog_kept = dialog_kept;
        doubt
    }

    /// The same doubt with the return codes and deviations of the answer.
    #[must_use]
    pub(crate) fn with_answer(mut self, feedback: FeedbackSet, deviations: Vec<Deviation>) -> Self {
        self.0.feedback = Some(feedback);
        self.0.deviations = deviations;
        self
    }

    /// The same doubt with the error that caused it. Return codes the cause
    /// carries become the doubt's own, if it has none yet.
    #[must_use]
    pub(crate) fn with_cause(mut self, cause: Error) -> Self {
        if self.0.feedback.is_none() {
            self.0.feedback = cause.feedback().cloned();
        }
        if self.0.deviations.is_empty() {
            self.0.deviations = cause.deviations().to_vec();
        }
        self.0.cause = Some(Box::new(cause));
        self
    }

    /// The same doubt with a refusal of the credentials that followed it
    /// (a [`Error::WrongPin`], [`Error::AccessLocked`],
    /// [`Error::NewLoginData`], or an unreadable login answer that may have
    /// refused the PIN, [`ProtocolError::UnreadInitialisation`](crate::error::ProtocolError::UnreadInitialisation)):
    /// the order stays in doubt, and the application learns what the user
    /// must do.
    #[must_use]
    pub(crate) fn with_credentials_refusal(mut self, refusal: Error) -> Self {
        self.0.refusal = Some(Box::new(refusal));
        self
    }

    /// The same doubt with what the answer suggests about the keys.
    #[must_use]
    pub(crate) fn with_security_hint(mut self, hint: Option<SecurityError>) -> Self {
        self.0.security_hint = hint;
        self
    }

    /// The same doubt with the application's reference of the order.
    #[must_use]
    pub(crate) fn with_reference(mut self, reference: Option<OrderRef>) -> Self {
        self.0.reference = reference;
        self
    }

    /// Gives the doubt another reason.
    pub(crate) fn set_reason(&mut self, reason: DoubtReason) {
        self.0.reason = reason;
    }

    /// Notes the record entry a driver keeps for the order.
    pub(crate) fn set_intent(&mut self, intent: IntentId) {
        self.0.intent = Some(intent);
    }

    /// Why the order is in doubt.
    pub fn reason(&self) -> DoubtReason {
        self.0.reason
    }

    /// What became of the dialog ([`Error::dialog`]): unknown after a
    /// message without an answer, alive after a cancelled approval whose
    /// dialog was kept, closed otherwise.
    pub fn dialog(&self) -> DialogFate {
        match self.0.reason {
            DoubtReason::NoAnswer | DoubtReason::Interrupted => DialogFate::Unknown,
            _ if self.0.dialog_kept => DialogFate::Alive,
            _ => DialogFate::Closed,
        }
    }

    /// The entry of the order in the access's record of orders in doubt
    /// (`Access::orders_in_doubt`), where a driver sent it.
    pub fn intent(&self) -> Option<IntentId> {
        self.0.intent
    }

    /// The application's reference of the order, if it gave one.
    pub fn reference(&self) -> Option<&OrderRef> {
        self.0.reference.as_ref()
    }

    /// Every return code of the bank's answer, if one arrived.
    pub fn feedback(&self) -> Option<&FeedbackSet> {
        self.0.feedback.as_ref()
    }

    /// Every accepted deviation from the standard in the bank's answer.
    pub fn deviations(&self) -> &[Deviation] {
        &self.0.deviations
    }

    /// The error that left the order in doubt, if there was one besides the
    /// return codes: the transport failure, the unreadable answer, the
    /// refused status request.
    pub fn cause(&self) -> Option<&Error> {
        self.0.cause.as_deref()
    }

    /// The bank's refusal of the credentials that came with the doubt, if
    /// any: [`Error::WrongPin`], [`Error::AccessLocked`] or
    /// [`Error::NewLoginData`], as the cause of the doubt (a refused status
    /// request) or after it (the login of a new dialog the status request
    /// was to be repeated in). After it, it can
    /// also be [`ProtocolError::UnreadInitialisation`](crate::error::ProtocolError::UnreadInitialisation):
    /// that login's answer could not be read and may have refused the PIN.
    ///
    /// An order in doubt with a refused PIN is two facts: the order must be
    /// settled ([`Error::order_fate`] stays [`OrderFate::InDoubt`](super::OrderFate::InDoubt)),
    /// and the PIN must never be used again. [`Error::remedy`] gives the
    /// remedy of this refusal ([`Remedy::AskForPin`](crate::error::Remedy::AskForPin)
    /// for a wrong PIN), because a reused PIN counts towards the bank's lock.
    /// So check [`Error::order_fate`] first, then [`Error::remedy`]: a user
    /// interface that matches on the remedy alone never shows the order in
    /// doubt.
    pub fn credentials_refusal(&self) -> Option<&Error> {
        let refuses =
            |error: &&Error| matches!(error, Error::WrongPin(_) | Error::AccessLocked(_) | Error::NewLoginData(_));
        let in_cause = self.cause().and_then(|cause| match cause {
            Error::InDoubt(doubt) => doubt.credentials_refusal(),
            other => Some(other).filter(refuses),
        });
        in_cause.or(self.0.refusal.as_deref())
    }

    /// What an answer that nothing authenticates suggests about the keys,
    /// as information only: [`SecurityError::BankKeysOutdated`] for 9030
    /// "Fehler bei Entschlüsselung" in clear text without the bank's
    /// signature (HBCI B.3.1.1.3). Unauthenticated, it decides nothing: the
    /// order stays in doubt, and the bank's keys are fetched again only with
    /// the user's verification against the bank's letter.
    pub fn security_hint(&self) -> Option<&SecurityError> {
        self.0.security_hint.as_ref()
    }
}

impl fmt::Display for InDoubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0.reason {
            DoubtReason::NoAnswer => "the connection failed after the order was sent",
            DoubtReason::UnreadableAnswer => "the answer to the order cannot be read",
            DoubtReason::AnswerOpen => "the bank's answer does not say whether the order was executed",
            DoubtReason::StatusUnknown => "the status of the approval could not be obtained",
            DoubtReason::ChallengeDropped => "the challenge of the order was given up",
            DoubtReason::Interrupted => "the call was interrupted while the order was sent",
        })?;
        f.write_str(": it may or may not have been executed")
    }
}

impl std::error::Error for InDoubt {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.cause.as_deref().map(|cause| cause as &(dyn std::error::Error + 'static))
    }
}
