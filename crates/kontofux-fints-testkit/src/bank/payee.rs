//! The outcomes of a Verification of Payee at the mock bank [VOP C.10.7,
//! E.8.1].

use std::time::Duration;

/// What the payee's bank finds when it compares the payee's name with the
/// account, and how the mock bank steers the flow with return codes. The
/// flow is steered by the return codes, not by the result [VOP E.8.1].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PayeeOutcome {
    /// `RCVC`: the name matches. Return code 3091: no `HKVPA` needed, the
    /// result travels with the TAN or decoupled challenge [VOP E.8.1 (3)].
    Match,
    /// `RCVC`, but the bank answers 3945 all the same and expects the order
    /// again with `HKVPA` [VOP E.8.1, note on 3945].
    MatchConfirmationRequired,
    /// `RCVC` with 0025 and without 3091: the authorisation follows, and the
    /// bank expects `HKVPA` with the VoP-ID together with the answer to the
    /// challenge [VOP E.8.1 (3)].
    MatchConfirmedWithTan,
    /// `RVMC`: a close match; the bank reports the name it has on record.
    /// Return code 3090 and 3945 [VOP E.8.1 (4), (5)].
    CloseMatch {
        /// The name the payee's bank has on record.
        actual_name: String,
    },
    /// `RVNM`: no match. Return codes 3090 and 3945.
    NoMatch,
    /// `RVNA`: the check was not possible. Return codes 3090 and 3945.
    NotApplicable {
        /// The bank's reason ("Grund RVNA"), if it gives one.
        reason: Option<String>,
    },
    /// `PDNG`: the result is still being computed. Return code 3093 with a
    /// polling id for `rounds` requests, then `result`
    /// [VOP C.10.7.1.1, E.8.1 (6)].
    Pending {
        /// How many requests answer "pending" before the result.
        rounds: u32,
        /// The waiting time the bank announces.
        wait: Duration,
        /// The result after the last pending round.
        result: Box<PayeeOutcome>,
    },
    /// The bank waives the check (for example for small amounts) and
    /// executes the order at once: return codes 3091 and 3076
    /// [VOP E.8.1 (2)].
    Exempt,
}

impl PayeeOutcome {
    /// [`Self::Pending`] for `rounds` requests with a wait of one second,
    /// then `result`.
    pub fn pending(rounds: u32, result: Self) -> Self {
        Self::Pending { rounds, wait: Duration::from_secs(1), result: Box::new(result) }
    }

    /// Whether the outcome needs the user's confirmation with `HKVPA`
    /// before the order can be authorised (return code 3945).
    pub fn needs_confirmation(&self) -> bool {
        match self {
            Self::Match | Self::MatchConfirmedWithTan | Self::Exempt => false,
            Self::Pending { result, .. } => result.needs_confirmation(),
            Self::MatchConfirmationRequired | Self::CloseMatch { .. } | Self::NoMatch | Self::NotApplicable { .. } => {
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deviations_and_a_void_approval_need_confirmation() {
        assert!(!PayeeOutcome::Match.needs_confirmation());
        assert!(!PayeeOutcome::Exempt.needs_confirmation());
        assert!(PayeeOutcome::NoMatch.needs_confirmation());
        assert!(PayeeOutcome::MatchConfirmationRequired.needs_confirmation());
        assert!(PayeeOutcome::pending(2, PayeeOutcome::NoMatch).needs_confirmation());
        assert!(!PayeeOutcome::pending(2, PayeeOutcome::Match).needs_confirmation());
    }
}
