//! TAN methods and TAN media of the mock bank [PINTAN B.4, C.3].

use std::time::Duration;

use kontofux_fints::types::{TanMediumName, TanMethodId};

/// One TAN method the bank offers and allows the test user (`HITANS`,
/// return code 3920) [PINTAN B.4.2, B.5.2].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockTanMethod {
    pub(crate) id: TanMethodId,
    pub(crate) name: String,
    pub(crate) flow: TanFlow,
    pub(crate) medium_required: bool,
    pub(crate) challenge: ChallengeContent,
    pub(crate) class: MethodClass,
}

/// How `HITANS` classifies a method [PINTAN D]: "Technische Identifikation
/// TAN-Verfahren", "DK TAN-Verfahren" and its version, "Challenge
/// strukturiert".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MethodClass {
    /// `None`: `Decoupled` for a decoupled method, `TAN` otherwise.
    pub(crate) technical_id: Option<String>,
    /// `None`: `Decoupled` for a decoupled method, left out otherwise.
    pub(crate) dk_method: Option<String>,
    pub(crate) dk_version: Option<String>,
    pub(crate) structured: bool,
}

/// How a TAN method authorises.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TanFlow {
    /// The user enters a TAN: process variant 2, return code 0030 with
    /// `HITAN` [PINTAN B.4.2.1].
    TwoStep,
    /// The user approves on another device; the client polls with process
    /// step S (return codes 3955, 3956) [PINTAN B.4.2.2].
    Decoupled(DecoupledPlan),
}

/// How the bank behaves while a decoupled approval is pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecoupledPlan {
    pub(crate) approve_after_polls: u32,
    pub(crate) max_polls: Option<u32>,
    pub(crate) wait: Duration,
    pub(crate) wait_for_push: bool,
    pub(crate) automatic_polling: bool,
}

impl Default for DecoupledPlan {
    /// Approved at the first status request; at most 10 requests, 2 seconds
    /// apart; automatic polling allowed.
    fn default() -> Self {
        Self {
            approve_after_polls: 0,
            max_polls: Some(10),
            wait: Duration::from_secs(2),
            wait_for_push: false,
            automatic_polling: true,
        }
    }
}

/// What the bank sends with a TAN challenge (`HITAN`) [PINTAN B.4.2.1].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeContent {
    pub(crate) text: String,
    /// "Challenge HHD_UC": flicker data, or an image in its container.
    pub(crate) hhd_uc: Option<Vec<u8>>,
}

impl Default for ChallengeContent {
    fn default() -> Self {
        Self { text: "Bitte geben Sie die TAN ein.".to_owned(), hhd_uc: None }
    }
}

impl MockTanMethod {
    /// A two-step method in which the user enters a TAN.
    pub fn two_step(id: TanMethodId, name: &str) -> Self {
        Self {
            id,
            name: name.to_owned(),
            flow: TanFlow::TwoStep,
            medium_required: false,
            challenge: ChallengeContent::default(),
            class: MethodClass::default(),
        }
    }

    /// A decoupled method (`HKTAN` version 7): approval on another device,
    /// granted at the first status request unless
    /// [`Self::approve_after_polls`] says otherwise.
    pub fn decoupled(id: TanMethodId, name: &str) -> Self {
        let challenge = ChallengeContent {
            text: "Bitte geben Sie den Auftrag in Ihrer App frei.".to_owned(),
            ..ChallengeContent::default()
        };
        Self { flow: TanFlow::Decoupled(DecoupledPlan::default()), challenge, ..Self::two_step(id, name) }
    }

    /// The method needs a TAN medium name ("Anzahl unterstützter aktiver
    /// TAN-Medien" > 0, "Bezeichnung des TAN-Mediums erforderlich" = 2)
    /// [PINTAN B.5.2].
    #[must_use]
    pub fn medium_required(mut self) -> Self {
        self.medium_required = true;
        self
    }

    /// The method's "DK TAN-Verfahren" and "Version DK-TAN-Verfahren"
    /// [PINTAN D], sent as given (also values the specification does not
    /// list). Without it a TAN method sends neither and a decoupled one
    /// `Decoupled`. The flow stays the method's: a `Decoupled` class on a
    /// [`Self::two_step`] method tells the client something the mock bank
    /// does not do.
    #[must_use]
    pub fn dk_method(mut self, method: &str, version: Option<&str>) -> Self {
        self.class.dk_method = Some(method.to_owned());
        self.class.dk_version = version.map(str::to_owned);
        self
    }

    /// The method's "Technische Identifikation TAN-Verfahren" [PINTAN D];
    /// without it `TAN`, or `Decoupled` for a decoupled method.
    #[must_use]
    pub fn technical_id(mut self, id: &str) -> Self {
        self.class.technical_id = Some(id.to_owned());
        self
    }

    /// "Challenge strukturiert" = `J` [PINTAN D]: the challenge text may hold
    /// formatting tags.
    #[must_use]
    pub fn structured_challenge(mut self) -> Self {
        self.class.structured = true;
        self
    }

    /// The challenge text the bank sends ("Challenge"). Tests check that the
    /// application gets it unaltered.
    #[must_use]
    pub fn challenge_text(mut self, text: &str) -> Self {
        self.challenge.text = text.to_owned();
        self
    }

    /// Sends a structured chipTAN challenge ("Challenge HHD_UC").
    #[must_use]
    pub fn hhd_uc(mut self, data: &[u8]) -> Self {
        self.challenge.hhd_uc = Some(data.to_vec());
        self
    }

    /// Sends an image to scan (photoTAN, QR-TAN) of the given media type,
    /// in "Challenge HHD_UC" as banks pack it: big-endian u16 length and
    /// MIME type, big-endian u16 length and image (a de-facto format,
    /// `kontofux-fints` docs/RESEARCH.md R 43). Replaces [`Self::hhd_uc`].
    /// Parts longer than 65535 bytes are cut to that length.
    #[must_use]
    pub fn image(mut self, media_type: &str, bytes: &[u8]) -> Self {
        let mut element = Vec::new();
        for part in [media_type.as_bytes(), bytes] {
            let part = part.get(..usize::from(u16::MAX)).unwrap_or(part);
            element.extend(u16::try_from(part.len()).unwrap_or(u16::MAX).to_be_bytes());
            element.extend_from_slice(part);
        }
        self.challenge.hhd_uc = Some(element);
        self
    }

    /// Decoupled only: the user approves after `polls` status requests that
    /// answered "still pending" (return code 3956). Zero approves at the
    /// first one.
    #[must_use]
    pub fn approve_after_polls(mut self, polls: u32) -> Self {
        self.decoupled_plan(|plan| plan.approve_after_polls = polls);
        self
    }

    /// Decoupled only: the most status requests the bank allows
    /// ("Maximale Anzahl Statusabfragen"); `None` leaves the field out.
    /// `Some(0)` is sent as `0`, which means "unlimited" [PINTAN D].
    #[must_use]
    pub fn max_polls(mut self, polls: Option<u32>) -> Self {
        self.decoupled_plan(|plan| plan.max_polls = polls);
        self
    }

    /// Decoupled only: the waiting time the bank announces before the
    /// first and between status requests.
    #[must_use]
    pub fn wait(mut self, wait: Duration) -> Self {
        self.decoupled_plan(|plan| plan.wait = wait);
        self
    }

    /// Decoupled only: the bank asks to wait for a push message first
    /// (return code 3957).
    #[must_use]
    pub fn wait_for_push(mut self) -> Self {
        self.decoupled_plan(|plan| plan.wait_for_push = true);
        self
    }

    /// Decoupled only: whether polling without a confirmation by the user
    /// is allowed ("Automatisierte Statusabfragen erlaubt").
    #[must_use]
    pub fn automatic_polling(mut self, allowed: bool) -> Self {
        self.decoupled_plan(|plan| plan.automatic_polling = allowed);
        self
    }

    /// The method's id.
    pub fn id(&self) -> TanMethodId {
        self.id
    }

    fn decoupled_plan(&mut self, change: impl FnOnce(&mut DecoupledPlan)) {
        if let TanFlow::Decoupled(plan) = &mut self.flow {
            change(plan);
        }
    }
}

/// One TAN medium of the user (`HITAB`) [PINTAN C.3.1].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockTanMedium {
    pub(crate) name: TanMediumName,
    pub(crate) active: bool,
}

impl MockTanMedium {
    /// An active medium.
    pub fn active(name: TanMediumName) -> Self {
        Self { name, active: true }
    }

    /// A medium that is registered but not active.
    pub fn inactive(name: TanMediumName) -> Self {
        Self { name, active: false }
    }
}
