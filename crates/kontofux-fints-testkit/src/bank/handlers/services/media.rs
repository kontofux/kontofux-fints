//! TAN media at the mock bank [PINTAN C.3]: phones registered (`HKMTR`,
//! or `HKMTS`), activated with the code the bank "sent by SMS" (`HKMTF`),
//! changed (`HKMTA`, or `HKMTB`) and removed (`HKTML`); TAN generators activated (`HKTAU`) and
//! synchronised (`HKTSY`). A phone is listed by `HKTAB` once it is active.
//!
//! `HKMTF`, `HKTML` and `HKTAU` come in the current version or, with
//! [`Scenario::segment_versions`], in the first [PINTAN E.2], as Sparkassen
//! offer them; each request is read in its own version.

use kontofux_fints::types::TanMediumName;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::pintan::{
    ActivationParameters, ActivationParametersV1, HimtasV3, HimtbsV3, HimtfsV1, HimtfsV3, HimtrsV3, HimtssV3, HitausV1,
    HitausV3, HitmlsV1, HitmlsV2, HitsysV1, HkmtaV3, HkmtbV3, HkmtfV1, HkmtfV3, HkmtrV3, HkmtsV3, HktauV1, HktauV3,
    HktmlV1, HktmlV2, HktsyV1, MediumRemoval, MobileParameters, SyncParameters,
};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{head, refuse};
use super::super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::tan::MockTanMedium;
use crate::bank::transaction::Transaction;

/// A parameter segment: the three elements of Formals D.6, then
/// `$parameters` if the segment has any.
macro_rules! parameter {
    ($segment:ident, $reference:expr $(, $parameters:expr)?) => {{
        let head = head()?;
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        let segment = $segment { max_orders, min_signatures, security_class $(, parameters: $parameters)? };
        deferred(segment, Some($reference))
    }};
}

/// The one parameter segment of a transaction with one version.
macro_rules! parameters {
    ($($arguments:tt)*) => {
        Ok(vec![parameter!($($arguments)*)])
    };
}

/// "SMS-Abbuchungskonto erforderlich" and "Zustimmung zur
/// Kontaktaufnahme unterstützt" of the scenario.
fn mobile_parameters(scenario: &Scenario) -> MobileParameters {
    let services = &scenario.services;
    MobileParameters {
        sms_account_required: services.sms_account_required,
        contact_consent_supported: services.contact_consent_supported,
    }
}

/// Makes `name` an active medium of the user.
fn activate(cx: &mut Cx<'_>, name: TanMediumName) {
    cx.services.media.retain(|medium| medium.name != name);
    cx.services.media.push(MockTanMedium::active(name));
}

/// Registers the phone `phone` as `name`: waiting for `HKMTF` (3939) with
/// an activation code in the scenario, active at once otherwise.
fn register(cx: &mut Cx<'_>, name: TanMediumName, phone: &str, sms_account: bool) {
    if cx.scenario.services.sms_account_required && !sms_account {
        refuse(cx, 9210, "SMS-Abbuchungskonto fehlt.");
        return;
    }
    cx.ledger.services.mobiles_registered.push((name.clone(), phone.to_owned()));
    cx.answer.segment(cx.reference, 20, "Auftrag verarbeitet.");
    if cx.scenario.services.activation_code.is_some() {
        cx.services.unactivated.push(name);
        let text = "mobileTAN-Freischaltung erforderlich. SMS-Freischaltcode wurde versendet.";
        cx.answer.segment(cx.reference, 3939, text);
    } else {
        activate(cx, name);
    }
}

/// Declares the handler of a registration, under either identifier
/// [PINTAN C.3.4.1.1].
macro_rules! registration {
    ($(#[$meta:meta])* $handler:ident => $transaction:ident, $request:ident, $parameters:ident) => {
        $(#[$meta])*
        pub(crate) struct $handler;

        impl Handler for $handler {
            fn transaction(&self) -> Transaction {
                Transaction::$transaction
            }

            fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
                parameters!($parameters, reference, mobile_parameters(scenario))
            }

            fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
                match decode::<$request>(*request) {
                    Ok(segment) => register(cx, segment.name, segment.phone.as_str(), segment.sms_account.is_some()),
                    Err(_) => refuse(cx, 9939, "Format der mobileTAN-Mobilrufnummer nicht korrekt."),
                }
                Ok(())
            }
        }
    };
}

registration!(
    /// `HKMTR` 3: the phone is registered.
    RegisterMobile => RegisterMobile, HkmtrV3, HimtrsV3
);
registration!(
    /// `HKMTS` 3: the registration under its second identifier.
    RegisterMobileSecond => RegisterMobileSecond, HkmtsV3, HimtssV3
);

/// `HKMTF` 3 or 1: the code the scenario "sent" activates a registered
/// phone; any other is declined with 9939.
pub(crate) struct ActivateMobile;

impl Handler for ActivateMobile {
    fn transaction(&self) -> Transaction {
        Transaction::ActivateMobile
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let versions = scenario.versions_of(Transaction::ActivateMobile, &[1, 3]);
        versions
            .into_iter()
            .map(|version| match version {
                1 => Ok(parameter!(HimtfsV1, reference)),
                _ => Ok(parameter!(HimtfsV3, reference)),
            })
            .collect()
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let activation = match request.head().version {
            1 => decode::<HkmtfV1>(*request).ok().map(|hkmtf| (hkmtf.name, hkmtf.activation_code.expose().to_vec())),
            _ => decode::<HkmtfV3>(*request).ok().map(|hkmtf| (hkmtf.name, hkmtf.activation_code.expose().to_vec())),
        };
        let expected = cx.scenario.services.activation_code.as_deref();
        let Some((name, _)) = activation.filter(|(name, code)| {
            expected.map(str::as_bytes) == Some(code.as_slice()) && cx.services.unactivated.contains(name)
        }) else {
            refuse(cx, 9939, "mobileTAN-Mobilrufnummer kann nicht freigeschaltet werden.");
            return Ok(());
        };
        cx.services.unactivated.retain(|unactivated| *unactivated != name);
        cx.ledger.services.mobiles_activated.push(name.clone());
        activate(cx, name);
        cx.answer.segment(cx.reference, 20, "Mobiltelefon für mobileTAN freigeschaltet.");
        Ok(())
    }
}

/// Renames the active phone `old` to `new`.
fn change(cx: &mut Cx<'_>, old: &TanMediumName, new: TanMediumName) {
    if !cx.services.media.iter().any(|medium| &medium.name == old) {
        refuse(cx, 9939, "alte mobileTAN-Mobilfunknummer existiert nicht oder ist nicht freigeschaltet.");
        return;
    }
    cx.services.media.retain(|medium| &medium.name != old);
    activate(cx, new);
    cx.answer.segment(cx.reference, 20, "Auftrag verarbeitet.");
}

/// Declares the handler of a change, under either identifier [PINTAN
/// C.3.4.3.1].
macro_rules! change {
    ($(#[$meta:meta])* $handler:ident => $transaction:ident, $request:ident, $parameters:ident) => {
        $(#[$meta])*
        pub(crate) struct $handler;

        impl Handler for $handler {
            fn transaction(&self) -> Transaction {
                Transaction::$transaction
            }

            fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
                parameters!($parameters, reference, mobile_parameters(scenario))
            }

            fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
                match decode::<$request>(*request) {
                    Ok(segment) => change(cx, &segment.old_name, segment.new_name),
                    Err(_) => refuse(cx, 9939, "Format der mobileTAN-Mobilrufnummer nicht korrekt."),
                }
                Ok(())
            }
        }
    };
}

change!(
    /// `HKMTA` 3: an active phone gets its new name.
    ChangeMobile => ChangeMobile, HkmtaV3, HimtasV3
);
change!(
    /// `HKMTB` 3: the change under its second identifier.
    ChangeMobileSecond => ChangeMobileSecond, HkmtbV3, HimtbsV3
);

/// `HKTML` 2 or 1: the medium is deactivated (it stays listed as
/// available) or deleted.
pub(crate) struct RemoveTanMedium;

impl Handler for RemoveTanMedium {
    fn transaction(&self) -> Transaction {
        Transaction::RemoveTanMedium
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let versions = scenario.versions_of(Transaction::RemoveTanMedium, &[1, 2]);
        versions
            .into_iter()
            .map(|version| match version {
                1 => Ok(parameter!(HitmlsV1, reference)),
                _ => Ok(parameter!(HitmlsV2, reference)),
            })
            .collect()
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let removal = match request.head().version {
            1 => decode::<HktmlV1>(*request).ok().map(|hktml| (hktml.name, hktml.removal)),
            _ => decode::<HktmlV2>(*request).ok().map(|hktml| (hktml.name, hktml.removal)),
        };
        let Some((name, removal)) = removal else {
            refuse(cx, 9958, "TAN-Medium nicht bekannt.");
            return Ok(());
        };
        let delete = removal == MediumRemoval::Delete;
        if let Some(name) = &name {
            if !cx.services.media.iter().any(|medium| &medium.name == name) {
                refuse(cx, 9958, "TAN-Medium nicht bekannt.");
                return Ok(());
            }
            cx.services.media.retain(|medium| &medium.name != name);
            if !delete {
                cx.services.media.push(MockTanMedium::inactive(name.clone()));
            }
        }
        cx.ledger.services.media_removed.push((name, delete));
        cx.answer.segment(cx.reference, 20, "Auftrag verarbeitet.");
        Ok(())
    }
}

/// `HKTAU` 3 or 1: the card becomes the user's TAN generator.
pub(crate) struct ActivateTanGenerator;

impl Handler for ActivateTanGenerator {
    fn transaction(&self) -> Transaction {
        Transaction::ActivateTanGenerator
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let atc_and_tan_required = scenario.services.generator_confirmation_required;
        let (list_number_input, card_sequence_input) = (false, false);
        let versions = scenario.versions_of(Transaction::ActivateTanGenerator, &[1, 3]);
        versions
            .into_iter()
            .map(|version| match version {
                1 => {
                    let parameters =
                        ActivationParametersV1 { list_number_input, card_sequence_input, atc_and_tan_required };
                    Ok(parameter!(HitausV1, reference, parameters))
                }
                _ => {
                    let parameters = ActivationParameters {
                        list_number_input,
                        card_sequence_input,
                        atc_and_tan_required,
                        card_kind_allowed: false,
                        account_required: false,
                        card_kinds: Vec::new(),
                    };
                    Ok(parameter!(HitausV3, reference, parameters))
                }
            })
            .collect()
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let card = match request.head().version {
            1 => decode::<HktauV1>(*request)
                .ok()
                .map(|hktau| (hktau.card_number, hktau.atc.is_some() && hktau.tan.is_some())),
            _ => decode::<HktauV3>(*request)
                .ok()
                .map(|hktau| (hktau.card_number, hktau.atc.is_some() && hktau.tan.is_some())),
        };
        let required = cx.scenario.services.generator_confirmation_required;
        let Some(card) = card.filter(|(_, confirmed)| !required || *confirmed).and_then(|(card, _)| card) else {
            refuse(cx, 9935, "An- bzw. Ummeldung fehlgeschlagen.");
            return Ok(());
        };
        cx.ledger.services.generators_activated.push(card.as_str().to_owned());
        cx.answer.segment(cx.reference, 20, "An- bzw. Ummeldung erfolgreich.");
        Ok(())
    }
}

/// `HKTSY` 1: the generator is in step again; the TAN it showed is taken
/// as it is (the test bank has no generator to check it against).
pub(crate) struct SynchronizeTanGenerator;

impl Handler for SynchronizeTanGenerator {
    fn transaction(&self) -> Transaction {
        Transaction::SynchronizeTanGenerator
    }

    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        parameters!(HitsysV1, reference, SyncParameters { card_number_input: false, card_sequence_input: false })
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hktsy) = decode::<HktsyV1>(*request) else {
            refuse(cx, 9010, "Synchronisierung fehlgeschlagen.");
            return Ok(());
        };
        let atc = u32::try_from(hktsy.atc.get()).unwrap_or(u32::MAX);
        cx.services.generator_out_of_sync = false;
        cx.ledger.services.generator_syncs.push(atc);
        cx.answer.segment(cx.reference, 20, "Synchronisierung erfolgreich.");
        Ok(())
    }
}
