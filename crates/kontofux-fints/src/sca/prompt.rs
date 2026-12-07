//! What a challenge shows the user: the TAN prompt and the decoupled
//! prompt [PINTAN B.4.2].

use std::fmt;
use std::time::Duration;

use super::payee::PayeeCheck;
use crate::types::Timestamp;

/// What to show the user who must enter a TAN.
///
/// The library hands over the bank's data; rendering (flicker code, image)
/// is the application's job.
#[derive(Clone, PartialEq, Eq)]
pub struct TanPrompt {
    pub(crate) text: String,
    pub(crate) hhd_uc: Option<Vec<u8>>,
    pub(crate) medium: Option<String>,
    pub(crate) payee: Option<PayeeCheck>,
    pub(crate) valid_until: Option<Timestamp>,
}

impl TanPrompt {
    /// The bank's challenge text. Must be shown unaltered: it is how the user
    /// checks what the TAN authorises.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// "Challenge HHD_UC", exactly as the bank sent it [PINTAN D
    /// "Challenge HHD_UC"]: one binary element whose content depends on the
    /// TAN method. For chipTAN it is the data from which an application
    /// derives the flicker code; for photoTAN and QR codes it usually holds
    /// an image, which [`MatrixCode::decode`](super::MatrixCode::decode)
    /// reads.
    pub fn hhd_uc(&self) -> Option<&[u8]> {
        self.hhd_uc.as_deref()
    }

    /// The TAN medium the bank expects the TAN from.
    pub fn medium(&self) -> Option<&str> {
        self.medium.as_deref()
    }

    /// The Verification of Payee result that came with the challenge, when
    /// the bank needs no separate confirmation for it (return code 3091).
    pub fn payee(&self) -> Option<&PayeeCheck> {
        self.payee.as_ref()
    }

    /// Until when the bank accepts the TAN ("Gültigkeitsdatum und -uhrzeit
    /// für Challenge", PINTAN D), if it said so: date and time as the bank
    /// sent them, in its local time (the protocol names no time zone). A
    /// challenge past it will be refused; show it as a countdown.
    pub fn valid_until(&self) -> Option<Timestamp> {
        self.valid_until
    }
}

impl fmt::Debug for TanPrompt {
    /// The challenge names the order: sizes and presence only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TanPrompt")
            .field("text_len", &self.text.len())
            .field("hhd_uc_len", &self.hhd_uc.as_ref().map(Vec::len))
            .field("has_medium", &self.medium.is_some())
            .field("payee", &self.payee)
            .field("valid_until", &self.valid_until)
            .finish()
    }
}

/// What to show the user who must approve on another device, and how to
/// poll for the approval.
#[derive(Clone, PartialEq, Eq)]
pub struct DecoupledPrompt {
    pub(crate) text: String,
    pub(crate) wait: Duration,
    pub(crate) polls_left: Option<u32>,
    pub(crate) wait_for_push: bool,
    pub(crate) automatic_polling: bool,
    pub(crate) payee: Option<PayeeCheck>,
    pub(crate) valid_until: Option<Timestamp>,
}

impl DecoupledPrompt {
    /// The bank's instructions. Must be shown unaltered.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// How long the bank asks the client to wait before the next status
    /// request. The library does not sleep: waiting is the application's
    /// business.
    pub fn wait(&self) -> Duration {
        self.wait
    }

    /// How many status requests the bank still allows; `None` if unlimited,
    /// also when the bank's parameters give the maximum as `0`, which the
    /// standard defines as unlimited (PINTAN D "Maximale Anzahl
    /// Statusabfragen Decoupled").
    /// The library refuses to poll beyond the maximum, because a bank may
    /// treat that like a wrong TAN (PINTAN D).
    pub fn polls_left(&self) -> Option<u32> {
        self.polls_left
    }

    /// Whether the bank asked to wait for a push message before polling
    /// (return code 3957).
    pub fn wait_for_push(&self) -> bool {
        self.wait_for_push
    }

    /// Whether the bank allows polling without the user confirming in the
    /// application that the approval was given.
    pub fn automatic_polling_allowed(&self) -> bool {
        self.automatic_polling
    }

    /// The Verification of Payee result that came with the challenge. The
    /// standard asks to show a positive result next to the approval request.
    pub fn payee(&self) -> Option<&PayeeCheck> {
        self.payee.as_ref()
    }

    /// Until when the bank accepts the approval, if it said so
    /// ([`TanPrompt::valid_until`]).
    pub fn valid_until(&self) -> Option<Timestamp> {
        self.valid_until
    }
}

impl fmt::Debug for DecoupledPrompt {
    /// The instructions may name the order: sizes and polling rules only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecoupledPrompt")
            .field("text_len", &self.text.len())
            .field("wait", &self.wait)
            .field("polls_left", &self.polls_left)
            .field("wait_for_push", &self.wait_for_push)
            .field("automatic_polling", &self.automatic_polling)
            .field("payee", &self.payee)
            .finish()
    }
}
