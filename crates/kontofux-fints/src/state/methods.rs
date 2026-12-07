//! The two-step TAN methods of the bank parameter data (`HITANS`, PINTAN
//! B.5.2 c, D "Verfahrensparameter Zwei-Schritt-Verfahren") and the
//! method the user chooses.

use std::time::Duration;

use super::presentation::TanPresentation;
use crate::types::TanMethodId;
use crate::v3::segment::element::An;
use crate::v3::segment::pintan::{MultiTanTiming, Requirement, TwoStepMethodV6, TwoStepMethodV7};

/// What a method tells the user and the application about itself [PINTAN
/// D]: kept by the engine's parameters and by the method the user chooses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MethodProfile {
    /// "Name des Zwei-Schritt-Verfahrens", for display.
    pub(crate) name: String,
    /// "Technische Identifikation TAN-Verfahren".
    pub(crate) technical_id: String,
    /// "DK TAN-Verfahren" (`HITANS` 7) or "ZKA TAN-Verfahren" (`HITANS` 6).
    pub(crate) presentation: TanPresentation,
    /// "Version DK-TAN-Verfahren" / "Version ZKA-TAN-Verfahren".
    pub(crate) presentation_version: Option<String>,
    /// "Challenge strukturiert".
    pub(crate) challenge_structured: bool,
}

impl MethodProfile {
    fn read(
        name: &An<30>,
        technical_id: &An<30>,
        presentation: TanPresentation,
        version: Option<&An<10>>,
        structured: bool,
    ) -> Self {
        Self {
            name: name.as_str().to_owned(),
            technical_id: technical_id.as_str().to_owned(),
            presentation,
            presentation_version: version.map(|version| version.as_str().to_owned()),
            challenge_structured: structured,
        }
    }

    /// A profile of a method without a class, for the unit tests of the
    /// state; `decoupled` makes it a `Decoupled` one.
    #[cfg(test)]
    pub(crate) fn for_test(name: &str, decoupled: bool) -> Self {
        let presentation = if decoupled { TanPresentation::Decoupled } else { TanPresentation::Unclassified };
        let technical_id = name.to_owned();
        Self {
            name: name.to_owned(),
            technical_id,
            presentation,
            presentation_version: None,
            challenge_structured: false,
        }
    }
}

/// What the engine needs to know about one two-step TAN method from the
/// bank's `HITANS` (PINTAN B.5.1 c, B.5.2 c, D "Verfahrensparameter
/// Zwei-Schritt-Verfahren").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MethodParameters {
    pub(crate) id: TanMethodId,
    pub(crate) profile: MethodProfile,
    /// The `HITANS` version that describes the method: `HKTAN` is sent in
    /// the same version (PINTAN B.5).
    pub(crate) version: u16,
    /// "Bezeichnung des TAN-Mediums erforderlich" = 2.
    pub(crate) medium_required: bool,
    pub(crate) max_polls: Option<u32>,
    pub(crate) first_wait: Duration,
    pub(crate) next_wait: Duration,
    pub(crate) automatic_polling: bool,
    /// The two steps of an order may happen in different dialogs, linked by
    /// the order reference: "TAN Zeit- und Dialogbezug" 2 or 3 (PINTAN
    /// B.1, D "TAN zeitversetzt / dialogübergreifend erlaubt").
    pub(crate) cross_dialog: bool,
}

/// Whether "TAN Zeit- und Dialogbezug" allows the steps of an order in
/// different dialogs (PINTAN D).
fn cross_dialog(timing: MultiTanTiming) -> bool {
    matches!(timing, MultiTanTiming::Asynchronous | MultiTanTiming::Both)
}

/// "Maximale Anzahl Statusabfragen Decoupled": `0` (and an absent field)
/// allows any number of status requests [PINTAN D].
fn max_polls(field: Option<crate::v3::segment::element::Num<3>>) -> Option<u32> {
    field.and_then(|polls| u32::try_from(polls.get()).ok()).filter(|&polls| polls > 0)
}

impl MethodParameters {
    pub(super) fn from_v7(method: &TwoStepMethodV7) -> Self {
        let presentation = TanPresentation::from_dk(method.dk_method.as_ref().map(An::as_str));
        let seconds = |value: Option<crate::v3::segment::element::Num<3>>| {
            Duration::from_secs(value.map_or(0, |value| value.get()))
        };
        Self {
            id: method.function,
            profile: MethodProfile::read(
                &method.name,
                &method.technical_id,
                presentation,
                method.dk_version.as_ref(),
                method.challenge_structured,
            ),
            version: 7,
            medium_required: method.medium_name == Requirement::Required,
            max_polls: max_polls(method.max_polls),
            first_wait: seconds(method.first_wait),
            next_wait: seconds(method.next_wait),
            automatic_polling: method.automatic_polling.unwrap_or(false),
            cross_dialog: cross_dialog(method.multi_tan_timing),
        }
    }

    pub(super) fn from_v6(method: &TwoStepMethodV6) -> Self {
        Self {
            id: method.function,
            profile: MethodProfile::read(
                &method.name,
                &method.technical_id,
                TanPresentation::from_zka(method.dk_method.as_ref().map(An::as_str)),
                method.dk_version.as_ref(),
                method.challenge_structured,
            ),
            version: 6,
            medium_required: method.medium_name == Requirement::Required,
            max_polls: None,
            first_wait: Duration::ZERO,
            next_wait: Duration::ZERO,
            automatic_polling: false,
            cross_dialog: cross_dialog(method.multi_tan_timing),
        }
    }

    /// Whether the method is decoupled: "DK TAN-Verfahren" `Decoupled` or
    /// `DecoupledPush` (PINTAN B.4.2.2).
    pub(crate) fn decoupled(&self) -> bool {
        self.profile.presentation.is_decoupled()
    }
}

/// One TAN method the user can choose: a two-step procedure from the
/// bank's `HITANS` parameters, listed with return code 3920 (PINTAN B.1,
/// B.8.2) or, while the bank never sent 3920, described in the parameters
/// alone ([`Self::is_confirmed`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TanMethod {
    pub(crate) id: TanMethodId,
    pub(crate) profile: MethodProfile,
    pub(crate) medium_required: bool,
    pub(crate) confirmed: bool,
}

impl TanMethod {
    /// The security function that selects this method for a dialog.
    pub fn id(&self) -> TanMethodId {
        self.id
    }

    /// The bank's name for the method, for display only: how the method
    /// presents its challenge is [`Self::presentation`].
    pub fn name(&self) -> &str {
        &self.profile.name
    }

    /// How the method presents its challenge, as the bank classifies it
    /// ("DK TAN-Verfahren", PINTAN D).
    pub fn presentation(&self) -> &TanPresentation {
        &self.profile.presentation
    }

    /// The version of the class of [`Self::presentation`], as the bank
    /// sent it ("Version DK-TAN-Verfahren", PINTAN D): for `HHD` and
    /// `HHDOPT1` the HHD version, such as `1.4`, which tells the layout of
    /// the chipTAN data.
    pub fn presentation_version(&self) -> Option<&str> {
        self.profile.presentation_version.as_deref()
    }

    /// The bank's key for the method ("Technische Identifikation
    /// TAN-Verfahren", PINTAN D): meant for the application's own reference
    /// to the method, not for display. Banks should keep it stable; its
    /// values are the bank's own.
    pub fn technical_id(&self) -> &str {
        &self.profile.technical_id
    }

    /// Whether the challenge text may hold the formatting tags `<br>`,
    /// `<p>`, `<b>`, `<i>`, `<u>`, `<ul>`, `<ol>`, `<li>`, not nested, for
    /// the application to render ("Challenge strukturiert", PINTAN D
    /// "Challenge").
    pub fn challenge_is_structured(&self) -> bool {
        self.profile.challenge_structured
    }

    /// Whether the order is approved on another device instead of by a TAN
    /// ("Decoupled", PINTAN B.4.2.2): [`TanPresentation::is_decoupled`].
    pub fn is_decoupled(&self) -> bool {
        self.profile.presentation.is_decoupled()
    }

    /// Whether the name of a TAN medium must be sent with this method.
    pub fn medium_required(&self) -> bool {
        self.medium_required
    }

    /// Whether the bank listed the method as allowed for the user (return
    /// code 3920). An unconfirmed method is one the bank describes but has
    /// not confirmed for the user yet: it may refuse it.
    pub fn is_confirmed(&self) -> bool {
        self.confirmed
    }

    pub(crate) fn of(parameters: &MethodParameters, confirmed: bool) -> Self {
        Self {
            id: parameters.id,
            profile: parameters.profile.clone(),
            medium_required: parameters.medium_required,
            confirmed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_timing_2_or_3_lets_an_order_cross_dialogs() {
        // [PINTAN D] "TAN Zeit- und Dialogbezug": 2 "zeitversetzt /
        // dialogübergreifend erlaubt", 3 "beide Verfahren unterstützt".
        assert!(cross_dialog(MultiTanTiming::Asynchronous) && cross_dialog(MultiTanTiming::Both));
        assert!(!cross_dialog(MultiTanTiming::Synchronous) && !cross_dialog(MultiTanTiming::NotApplicable));
    }

    #[test]
    fn zero_or_no_maximum_of_status_requests_means_no_limit() {
        // [PINTAN D] "Maximale Anzahl Statusabfragen Decoupled": 0 =
        // "unendlich viele Abfragen".
        let num = |value| crate::v3::segment::element::Num::<3>::new(value).ok();
        assert_eq!(max_polls(num(0)), None);
        assert_eq!(max_polls(None), None);
        assert_eq!(max_polls(num(1)), Some(1));
        assert_eq!(max_polls(num(999)), Some(999));
    }
}
