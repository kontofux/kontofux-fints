//! The result of a Verification of Payee and the bank's notice that goes
//! with it [VOP C.10.7].

use std::fmt;
use std::time::Duration;

use crate::payload::Payload;
use crate::types::Timestamp;

/// The result of a Verification of Payee, as far as the bank reported it.
///
/// `Debug` does not print the payee's name or the bank's reason.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PayeeStatus {
    /// The name matches (`RCVC`).
    Match,
    /// No single result, only a code for the payee check: 0025 or 3091
    /// [Codes B.1, B.3]. 0025 has two meanings, "Keine Namensabweichung"
    /// and "Namensabgleich wird noch nicht durchgeführt" (a bank that offers
    /// the check without making it yet): this is not a verified match.
    /// Show the bank's text.
    NoDeviationReported {
        /// The bank's text of the code, to show to the user.
        text: Option<String>,
    },
    /// The name matches closely (`RVMC`).
    CloseMatch {
        /// The name the payee's bank has on record, to show to the user.
        actual_name: Option<String>,
    },
    /// The name does not match (`RVNM`).
    NoMatch,
    /// The check was not possible (`RVNA`), for example because the payee's
    /// bank did not answer or the account is no payment account.
    NotApplicable {
        /// The bank's explanation ("Grund RVNA", `an ..256`), if it gave one
        /// [VOP D, "Grund RVNA"]. To be shown to the user.
        reason: Option<String>,
    },
    /// The result is still being computed; ask again after `wait`.
    Pending {
        /// How long the bank asks to wait before the next request.
        wait: Duration,
    },
    /// The result is only available as a payment status report
    /// ([`PayeeCheck::report`]), as for batches, or the bank sent none.
    SeeReport,
    /// No check took place because the application waived it for a batch
    /// (`HKVOO`, "Opt-Out";
    /// [`BatchTransfer::without_payee_verification`](crate::op::BatchTransfer::without_payee_verification)).
    /// The bank's notice about authorising without a check
    /// ("Aufklärungstext Opt-Out") must be shown [VOP C.10.7.2].
    Waived,
}

impl fmt::Debug for PayeeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Match => f.write_str("Match"),
            Self::NoDeviationReported { text } => {
                f.debug_struct("NoDeviationReported").field("has_text", &text.is_some()).finish()
            }
            Self::CloseMatch { actual_name } => {
                f.debug_struct("CloseMatch").field("has_actual_name", &actual_name.is_some()).finish()
            }
            Self::NoMatch => f.write_str("NoMatch"),
            Self::NotApplicable { reason } => {
                f.debug_struct("NotApplicable").field("has_reason", &reason.is_some()).finish()
            }
            Self::Pending { wait } => f.debug_struct("Pending").field("wait", wait).finish(),
            Self::SeeReport => f.write_str("SeeReport"),
            Self::Waived => f.write_str("Waived"),
        }
    }
}

/// A Verification of Payee result and what belongs to it.
///
/// The flow is steered by the bank's return codes, not by this result
/// [VOP E.8.1]: a bank may ask for confirmation even of a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayeeCheck {
    pub(crate) status: PayeeStatus,
    pub(crate) notice: Option<String>,
    pub(crate) structured_notice: bool,
    pub(crate) report: Option<Payload>,
    pub(crate) valid_until: Option<Timestamp>,
    /// What the bank reported already while the check goes on; only with
    /// [`PayeeStatus::Pending`], and never a status without a result.
    pub(crate) interim: Option<PayeeStatus>,
}

impl PayeeCheck {
    /// The result.
    pub fn status(&self) -> &PayeeStatus {
        &self.status
    }

    /// What the bank reported of the result already, while
    /// [`Self::status`] is [`PayeeStatus::Pending`]: it is not final, and
    /// later answers may not repeat it. `None` if the bank reported nothing
    /// yet, and once the check is over.
    ///
    /// An application shows a warning from it ([`PayeeStatus::CloseMatch`],
    /// [`PayeeStatus::NoMatch`], [`PayeeStatus::NotApplicable`]) and keeps
    /// it beyond the end of the check, until something replaces it. Only a
    /// final status that names a result does ([`PayeeStatus::Match`],
    /// [`PayeeStatus::CloseMatch`], [`PayeeStatus::NoMatch`],
    /// [`PayeeStatus::NotApplicable`]), or a final report that can be read.
    /// After a last answer that names none ([`PayeeStatus::SeeReport`]
    /// without a readable report, [`PayeeStatus::NoDeviationReported`]) the
    /// warning still stands. An interim [`PayeeStatus::Match`] is no
    /// verified match. What an interim payment status report says is in
    /// [`Self::report`].
    pub fn interim(&self) -> Option<&PayeeStatus> {
        self.interim.as_ref()
    }

    /// The bank's legal notice about authorising despite a deviation, or
    /// without a check ("Aufklärungstext"). **Must be shown to the user**
    /// before the order is confirmed [VOP C.10.7.1.1, C.10.7.2], as
    /// [`Self::notice_is_structured`] says.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Whether the bank allows the notice to carry formatting marks
    /// ("Aufklärungstext strukturiert" in `HIVPPS`/`HIVOOS`): `<br>`, `<p>`,
    /// `<b>`, `<i>`, `<u>`, `<ul>`, `<ol>`, `<li>` and `<a href="…">`, to
    /// be rendered by the application. Otherwise the notice is plain text,
    /// and anything that looks like a mark is shown as it is
    /// [VOP D, "Aufklärungstext strukturiert"].
    ///
    /// The marks come from the bank: an application that renders them
    /// allows exactly these, escapes everything else and treats links as
    /// untrusted.
    pub fn notice_is_structured(&self) -> bool {
        self.structured_notice
    }

    /// Until when the result can be confirmed ("VOP-ID gültig bis" of
    /// `HIVPP` [VOP C.10.7.1.1]): a later confirmation is refused by the
    /// bank, the order must then be checked again. A date without a time
    /// is valid to its end (23:59:59). `None` if the bank does not say.
    pub fn valid_until(&self) -> Option<Timestamp> {
        self.valid_until
    }

    /// The payment status report (pain.002) with the result per transaction,
    /// if the bank sent one. Parsing it is the job of a companion crate.
    pub fn report(&self) -> Option<&Payload> {
        self.report.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_shows_neither_names_nor_reasons() {
        let close = PayeeStatus::CloseMatch { actual_name: Some("Erika Mustermann".to_owned()) };
        assert_eq!(format!("{close:?}"), "CloseMatch { has_actual_name: true }");
        let not_applicable = PayeeStatus::NotApplicable { reason: Some("Konto Erika Mustermann".to_owned()) };
        assert_eq!(format!("{not_applicable:?}"), "NotApplicable { has_reason: true }");
    }
}
