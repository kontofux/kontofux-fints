//! The flows of `docs/GUIDE.md` and ARCHITECTURE §18, literally: the same
//! calls in the same order, with the driver each one shows, against the
//! mock bank. Where the documents' application code needs a user, the
//! test's `Ui` answers, and it records what it was shown, so the tests also
//! check that the bank's texts reach the user unaltered.

mod blocking;
mod client;
mod store;

use kontofux_fints::state::AccessState;
use kontofux_fints_testkit::bank::MockBank;
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};

/// The error type of the documents' application code.
type AppError = Box<dyn std::error::Error>;

/// A challenge text with characters outside ASCII, shown as the bank sent it.
const CHALLENGE_TEXT: &str = "Bitte bestätigen Sie die Überweisung über 12,50 EUR an Max Mustermann.";
/// The bank's notice about authorising despite a deviation.
const NOTICE: &str = "Der Name weicht ab. Bei Freigabe trotz Abweichung haftet die Bank nicht.";

pub(super) fn blocking_access(bank: &MockBank) -> kontofux_fints::blocking::Access<MockBank> {
    kontofux_fints::blocking::Access::builder(bank.setup(), bank.clone())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .build()
}

pub(super) fn client_access(bank: &MockBank, state: AccessState) -> kontofux_fints::client::Access<MockBank> {
    kontofux_fints::client::Access::builder(bank.setup(), bank.clone())
        .state(state)
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .build()
}
