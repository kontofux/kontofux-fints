//! What the bank refused besides an order: the user's credentials, a TAN,
//! or a dialog it no longer knows. Each payload keeps every return code of
//! the answer ([`FeedbackSet`]) and names the codes that decided.

use std::fmt;

use crate::feedback::{FeedbackSet, ReturnCode};
use crate::types::{CustomerId, UserId};

/// The bank refused the user's credentials or the access
/// ([`crate::Error::WrongPin`], [`crate::Error::AccessLocked`],
/// [`crate::Error::NewLoginData`]).
///
/// The message was not processed: the signature that authenticates it was
/// refused, and with it the whole message [Formals B.7.5.2]. **Never
/// retried automatically**: every attempt with a wrong PIN counts towards
/// the bank's lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    codes: Vec<ReturnCode>,
    feedback: FeedbackSet,
}

impl Refusal {
    /// A refusal decided by `codes`, with every return code of the answer.
    pub(crate) fn new(codes: Vec<ReturnCode>, feedback: FeedbackSet) -> Self {
        Self { codes, feedback }
    }

    /// The return codes that decided the refusal, in wire order.
    pub fn codes(&self) -> &[ReturnCode] {
        &self.codes
    }

    /// Every return code of the bank's answer.
    pub fn feedback(&self) -> &FeedbackSet {
        &self.feedback
    }

    /// The new user id of return code 3072 "Neue Anmeldedaten" (parameter
    /// 1), if the bank sent a valid one [Codes C.6].
    pub fn new_user_id(&self) -> Option<UserId> {
        self.new_login(0).and_then(|value| UserId::new(value).ok())
    }

    /// The new customer id of return code 3072 (parameter 2), if the bank
    /// sent a valid one [Codes C.6].
    pub fn new_customer_id(&self) -> Option<CustomerId> {
        self.new_login(1).and_then(|value| CustomerId::new(value).ok())
    }

    /// The new login name of return code 3072 (parameter 3), if the bank
    /// sent one [Codes C.6].
    pub fn new_login_name(&self) -> Option<&str> {
        self.new_login(2)
    }

    fn new_login(&self, index: usize) -> Option<&str> {
        let code = self.feedback.find(ReturnCode::NEW_LOGIN_DATA)?;
        code.parameters().get(index).map(String::as_str).filter(|value| !value.is_empty())
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, code) in self.codes.iter().enumerate() {
            let text = self.feedback.find(*code).map_or("", |feedback| feedback.text());
            write!(f, "{}{code} {text}", if index == 0 { "" } else { "; " })?;
        }
        Ok(())
    }
}

/// What was wrong with a TAN [Codes B.4].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TanProblem {
    /// 9941 "TAN ungültig".
    Wrong,
    /// 9943 "TAN bereits verbraucht".
    AlreadyUsed,
    /// 9951 "Zeitüberschreitung im Zwei-Schritt-Verfahren - TAN ungültig".
    TimedOut,
    /// 9941 for the `HKTAN` of a status request: the user or the bank
    /// refused the approval on the other device [PINTAN B.4.2.2; Codes
    /// B.4]. Not a refused PIN.
    ApprovalRefused,
}

/// The bank refused the TAN that answered a challenge
/// ([`crate::Error::WrongTan`]). The order it was to authorise was not
/// executed; submit it again for a new challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TanRefusal {
    problem: TanProblem,
    feedback: FeedbackSet,
    dialog_ended: bool,
}

impl TanRefusal {
    pub(crate) fn new(problem: TanProblem, feedback: FeedbackSet, dialog_ended: bool) -> Self {
        Self { problem, feedback, dialog_ended }
    }

    /// What was wrong with the TAN.
    pub fn problem(&self) -> TanProblem {
        self.problem
    }

    /// Every return code of the bank's answer.
    pub fn feedback(&self) -> &FeedbackSet {
        &self.feedback
    }

    /// Whether the bank refused the whole message and the dialog ended with
    /// it.
    pub fn dialog_ended(&self) -> bool {
        self.dialog_ended
    }
}

impl fmt::Display for TanRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.problem {
            TanProblem::Wrong => "the bank refused the TAN",
            TanProblem::AlreadyUsed => "the TAN was used before",
            TanProblem::TimedOut => "the time for the TAN ran out",
            TanProblem::ApprovalRefused => "the approval was refused",
        })
    }
}

/// The bank refused the answer to a challenge as a whole, before it
/// authorised anything: the dialog of the challenge is gone or the message
/// was not processed ([`crate::Error::DialogGone`]). Giving the same answer
/// again, in a new dialog where the bank allows that, cannot execute the
/// order twice [Formals B.7.5.2; PINTAN B.1].
///
/// For a PIN change or a lock ([`ChangePin`](crate::op::ChangePin),
/// [`LockPin`](crate::op::LockPin)) that the bank answers with nothing but
/// 9800, this is not the error but the [cause](crate::outcome::InDoubt::cause)
/// of an [`Error::InDoubt`](crate::Error::InDoubt): the bank may have executed
/// it before it ended the dialog, and the answer is not to be given again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogGone {
    feedback: FeedbackSet,
    unknown: bool,
}

impl DialogGone {
    /// A refusal with `feedback`; `unknown` when the codes prove that the
    /// bank no longer knows the dialog ([`DialogGone::dialog_unknown`]).
    pub(crate) fn new(feedback: FeedbackSet, unknown: bool) -> Self {
        Self { feedback, unknown }
    }

    /// Whether the codes prove that the bank no longer knows the dialog and
    /// say nothing else: 9800 for the message, and no code about the TAN,
    /// the order or its status [Formals C.1, B.7.5.2]. Only then do
    /// the drivers give the same answer again in a new dialog by
    /// themselves; after any other refusal they report this error and
    /// leave it to the application to submit the order anew.
    pub fn dialog_unknown(&self) -> bool {
        self.unknown
    }

    /// Every return code of the bank's answer.
    pub fn feedback(&self) -> &FeedbackSet {
        &self.feedback
    }
}

impl fmt::Display for DialogGone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the bank no longer knows the dialog of the challenge; nothing was authorised")
    }
}
