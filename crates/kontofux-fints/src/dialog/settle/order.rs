//! What goes on with an order while its answers are read: the order as it
//! is carried from challenge to challenge, and the one place where every
//! error about an order is settled (docs/API.md §4.1).

use super::super::build::Sent;
use super::super::continuation::Next;
use super::super::{Authenticated, Dialog, Operation};
use crate::error::Error;
use crate::feedback::{Class, ReturnCode};
use crate::outcome::{DoubtReason, InDoubt};
use crate::sca::{PayeeCheck, Suspended};
use crate::types::OrderRef;
use crate::v3::segment::pintan::TanProcess;

/// What belongs to the order while it goes on: the application's
/// reference, the payee check, and the VoP-ID to confirm with the answer.
pub(in crate::dialog) struct Order {
    pub(in crate::dialog) reference: Option<OrderRef>,
    /// The bank's id of the order the request acts on.
    pub(in crate::dialog) acts_on: Option<String>,
    pub(in crate::dialog) payee: Option<PayeeCheck>,
    pub(in crate::dialog) confirm: Option<Vec<u8>>,
    /// The payee check of this answer, shown with its challenge.
    pub(in crate::dialog) fresh: Option<PayeeCheck>,
}

impl Order {
    pub(super) fn learn(&mut self, check: Option<PayeeCheck>, confirm: Option<Vec<u8>>) {
        if let Some(check) = check {
            self.payee = Some(check.clone());
            self.fresh = Some(check);
        }
        self.confirm = confirm;
    }

    pub(in crate::dialog) fn suspend<O: Operation>(
        self,
        dialog: Dialog<Authenticated>,
        next: Next,
        payee: Option<PayeeCheck>,
    ) -> Suspended {
        Suspended {
            kind: O::KIND,
            segment: O::SEGMENT,
            dialog,
            next,
            reference: self.reference,
            acts_on: self.acts_on,
            payee,
            alone: false,
            not_sent: None,
        }
    }
}

/// What a request put at stake: whether it could execute an order, and
/// whether it asked for the status of a decoupled approval.
pub(super) struct Stake {
    order: bool,
    status_request: bool,
    reference: Option<OrderRef>,
}

impl Stake {
    pub(super) fn of(sent: &Sent) -> Self {
        let status_request = sent.hktan.is_some_and(|tan| tan.process == TanProcess::Status);
        Self { order: sent.order, status_request, reference: sent.reference.clone() }
    }

    /// Settles `error` for the order of the request: every error that does
    /// not say the order was certainly not executed is
    /// [`Error::InDoubt`], with `error` as its cause (docs/API.md §4.1,
    /// invariant 2). The status request of a decoupled approval proves
    /// nothing about the order but its acceptance, so every error about it
    /// is [`DoubtReason::StatusUnknown`] [PINTAN B.4.2.2].
    pub(super) fn settle(&self, error: Error) -> Error {
        if !self.order {
            return error;
        }
        let reason = match error {
            Error::InDoubt(mut doubt) => {
                if self.status_request {
                    doubt.set_reason(DoubtReason::StatusUnknown);
                }
                return Error::InDoubt(doubt);
            }
            // A lock that is only a warning (3938) does not reject the order
            // [Formals B.7.5.2]: it may have been executed beside it
            // [Codes B.3]; the lock is the doubt's cause.
            Error::AccessLocked(ref refusal) if warning_only(refusal.codes()) => DoubtReason::AnswerOpen,
            Error::Rejected(_)
            | Error::WrongTan(_)
            | Error::WrongPin(_)
            | Error::AccessLocked(_)
            | Error::DialogGone(_)
                if !self.status_request =>
            {
                return error;
            }
            // Raised before anything reached the bank, or not about the order.
            Error::NotOffered(_)
            | Error::Invalid(_)
            | Error::Setup(_)
            | Error::Choice(_)
            | Error::OrdersUnsettled(_)
            | Error::Store(_)
            | Error::Cancelled
            | Error::Busy
            | Error::WrongAccess
            | Error::State(_)
            | Error::NewLoginData(_) => return error,
            _ if self.status_request => DoubtReason::StatusUnknown,
            Error::Transport(_) => DoubtReason::NoAnswer,
            _ => DoubtReason::UnreadableAnswer,
        };
        Error::InDoubt(InDoubt::new(reason).with_cause(error).with_reference(self.reference.clone()))
    }
}

/// Whether every code of a refusal is a warning (class 3) [Codes B.3].
fn warning_only(codes: &[ReturnCode]) -> bool {
    codes.iter().all(|code| code.class() == Class::Warning)
}
