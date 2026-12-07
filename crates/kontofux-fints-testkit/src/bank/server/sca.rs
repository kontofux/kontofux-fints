//! Strong customer authentication at the mock bank: `HKTAN` process 4
//! with the login or an order (0030 and `HITAN` for a TAN, 3955 for an
//! approval on another device, 3076 for an exemption), and the answers to
//! it, process 2 with the TAN and process S, the status request (PINTAN
//! B.4.2, B.4.3).

use kontofux_fints::types::{SegmentId, TanMediumName};
use kontofux_fints::v3::segment::element::{An, Bytes, Token};
use kontofux_fints::v3::segment::pintan::{HitanV7, HktabV5, HktanV7, TanProcess};
use kontofux_fints::v3::segment::{EncodeError, Segment};

use kontofux_fints::v3::wire::RawSegment;

use super::init::{self, Opening};
use super::reply::{Answer, Code, deferred};
use super::request::{Request, decode};
use super::{MockDialog, Pending, Refusal, Work, orders, refused, vop};
use crate::bank::Bank;
use crate::bank::tan::{MockTanMethod, TanFlow};
use crate::bank::transaction::Sca;

/// An `HKTAN` as the bank reads it.
pub(crate) struct Hktan {
    pub(crate) number: u16,
    pub(crate) process: TanProcess,
    pub(crate) segment: Option<SegmentId>,
    pub(crate) reference: Option<String>,
    pub(crate) medium: Option<TanMediumName>,
}

fn read(raw: RawSegment<'_, '_>) -> Option<Hktan> {
    let hktan = decode::<HktanV7>(raw).ok()?;
    Some(Hktan {
        number: raw.head().number,
        process: hktan.process,
        segment: hktan.segment,
        reference: hktan.order_reference.map(|reference| reference.as_str().to_owned()),
        medium: hktan.medium,
    })
}

/// The `HKTAN` of a message, if it has one.
pub(crate) fn hktan(request: &Request<'_>) -> Option<Hktan> {
    read(request.find(HktanV7::ID)?)
}

/// The `HKTAN` of a message that answers a challenge: process 2 or S.
pub(crate) fn answer_of(request: &Request<'_>) -> Option<Hktan> {
    hktan(request).filter(|hktan| matches!(hktan.process, TanProcess::Two | TanProcess::Status))
}

/// The number of the `HKTAN` process 4 of a message.
pub(crate) fn process_four(request: &Request<'_>) -> Option<u16> {
    request.find(HktanV7::ID).or_else(|| request.find(SegmentId::from_static("HKTAN"))).map(|raw| raw.head().number)
}

/// The authentication of a login: none, an exemption, or a challenge that
/// suspends the rest of the initialisation.
pub(crate) fn login(
    bank: &mut Bank,
    request: &Request<'_>,
    answer: &mut Answer,
    opening: &Opening,
) -> Result<Option<Pending>, EncodeError> {
    let Some(hktan) = hktan(request) else { return Ok(None) };
    note_medium(bank, &hktan);
    let method = request.signature.as_ref().and_then(|signature| bank.scenario.method(signature.method)).cloned();
    let management = bank.scenario.services.management_sca && hktan.segment != Some(HktabV5::ID);
    let exempt = init::exempt(hktan.segment) && !management;
    let sca = if exempt || synchronising_with_approval(opening, method.as_ref()) {
        Sca::Exempt
    } else {
        bank.scenario.login_sca
    };
    match (sca, method) {
        (Sca::Required, Some(method)) => {
            let reference = bank.server.order_reference();
            challenge(answer, &hktan, &method, &reference)?;
            Ok(Some(opening.clone().pending(reference)))
        }
        (Sca::NotRequired, _) => {
            answer.segment(hktan.number, 20, "Auftrag ausgeführt.");
            Ok(None)
        }
        _ => {
            exempted(answer, &hktan)?;
            Ok(None)
        }
    }
}

/// A synchronisation with a decoupled method is exempt: the mock bank asks
/// for strong authentication of a synchronisation only with a TAN (see
/// [`Scenario::login_sca`](crate::bank::Scenario::login_sca)).
fn synchronising_with_approval(opening: &Opening, method: Option<&MockTanMethod>) -> bool {
    opening.synchronises() && method.is_some_and(|method| matches!(method.flow, TanFlow::Decoupled(_)))
}

/// The authentication of an order: what [`Sca`] the scenario asks for.
/// `None` when the order may be executed now.
pub(crate) fn order(
    bank: &mut Bank,
    request: &Request<'_>,
    answer: &mut Answer,
    sca: Sca,
    work: Work,
) -> Result<Option<Pending>, EncodeError> {
    let Some(hktan) = hktan(request) else { return Ok(None) };
    note_medium(bank, &hktan);
    let method = request.signature.as_ref().and_then(|signature| bank.scenario.method(signature.method)).cloned();
    match (sca, method) {
        (Sca::Required, Some(method)) => {
            let reference = bank.server.order_reference();
            challenge(answer, &hktan, &method, &reference)?;
            Ok(Some(Pending { reference, polls: 0, work }))
        }
        (Sca::Exempt, _) => {
            exempted(answer, &hktan)?;
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn note_medium(bank: &mut Bank, hktan: &Hktan) {
    if let Some(medium) = &hktan.medium {
        bank.ledger.tan_media_named.push(medium.clone());
    }
}

/// 0030 with the challenge, or 3955 with the instructions (PINTAN B.4.2).
fn challenge(answer: &mut Answer, hktan: &Hktan, method: &MockTanMethod, reference: &str) -> Result<(), EncodeError> {
    let decoupled = match &method.flow {
        TanFlow::Decoupled(plan) => Some(plan),
        TanFlow::TwoStep => None,
    };
    match decoupled {
        Some(plan) => {
            answer.segment(hktan.number, 3955, "Sicherheitsfreigabe erfolgt über anderen Kanal.");
            if plan.wait_for_push {
                answer.segment(hktan.number, 3957, "Warten auf Statusinformation.");
            }
        }
        None => drop(answer.segment(hktan.number, 30, "Auftrag empfangen - Sicherheitsfreigabe erforderlich.")),
    }
    let hhd_uc = method
        .challenge
        .hhd_uc
        .clone()
        .map(Bytes::new)
        .transpose()
        .map_err(|_| EncodeError::Invalid { field: "hhd_uc" })?;
    let hitan = HitanV7 {
        process: TanProcess::Four,
        order_hash: None,
        order_reference: Some(token(reference)?),
        challenge: Some(text(&method.challenge.text)?),
        challenge_hhd_uc: hhd_uc,
        valid_until: None,
        medium: hktan.medium.clone(),
    };
    answer.data(deferred(hitan, Some(hktan.number)));
    Ok(())
}

/// 3076 with the fillers `noref` and `nochallenge` (PINTAN B.4.3.3 (A)).
fn exempted(answer: &mut Answer, hktan: &Hktan) -> Result<(), EncodeError> {
    answer.segment(hktan.number, 3076, "Keine starke Authentifizierung erforderlich.");
    let hitan = HitanV7 {
        process: TanProcess::Four,
        order_hash: None,
        order_reference: Some(token("noref")?),
        challenge: Some(text("nochallenge")?),
        challenge_hhd_uc: None,
        valid_until: None,
        medium: None,
    };
    answer.data(deferred(hitan, Some(hktan.number)));
    Ok(())
}

fn text<const N: usize>(value: &str) -> Result<An<N>, EncodeError> {
    An::new(value).map_err(|_| EncodeError::Invalid { field: "text" })
}

fn token<const N: usize>(value: &str) -> Result<Token<N>, EncodeError> {
    Token::new(value).map_err(|_| EncodeError::Invalid { field: "order_reference" })
}

/// Answers `HKTAN` process 2 (the TAN) or S (a status request) in the
/// dialog of `request`.
pub(crate) fn authorise(bank: &mut Bank, request: &Request<'_>, hktan: &Hktan) -> Result<Answer, EncodeError> {
    let mut answer = Answer::default();
    let Some(mut pending) = waiting(bank, request, hktan) else {
        answer.message(9050, "Die Nachricht enthält Fehler.");
        answer.segment(hktan.number, 9210, "Auftragsreferenz unbekannt.");
        return Ok(answer);
    };
    if hktan.process == TanProcess::Status {
        bank.ledger.status_requests += 1;
        if !approved(bank, &pending, request) {
            pending.polls += 1;
            answer.segment(hktan.number, 3956, "Starke Kundenauthentifizierung noch ausstehend.");
            answer.data(deferred(hitan(TanProcess::Status, &pending.reference, true)?, Some(hktan.number)));
            put_back(bank, request, pending);
            return Ok(answer);
        }
    } else if !request
        .signature
        .as_ref()
        .and_then(|signature| signature.tan.as_ref())
        .is_some_and(|tan| tan.matches(&bank.scenario.tan))
    {
        return Ok(wrong_tan(bank, request, hktan, pending));
    }
    if let Work::Order { marks, .. } = &pending.work {
        if !vop::confirmed(bank, request, marks) {
            answer.message(9050, "Die Nachricht enthält Fehler.");
            answer.segment(hktan.number, 9010, "Bestätigung des Opt-Out (HKVPA) fehlt.");
            return Ok(answer);
        }
    }
    answer.segment(hktan.number, 20, "Der Auftrag wurde ausgeführt.");
    answer.data(deferred(hitan(hktan.process, &pending.reference, false)?, Some(hktan.number)));
    match pending.work {
        Work::Opening(opening) => init::deliver(bank, &opening, &mut answer, Some(hktan.number))?,
        Work::Order { transaction, segment, marks } => {
            orders::run(bank, transaction, &segment, &mut answer, hktan.number, &marks)?;
        }
    }
    Ok(answer)
}

/// The order or login that `hktan` answers: the one waiting in the
/// request's dialog, or an order of an ended dialog, found by its order
/// reference alone [PINTAN B.4.2.1 "dialogübergreifende Verarbeitung"].
fn waiting(bank: &mut Bank, request: &Request<'_>, hktan: &Hktan) -> Option<Pending> {
    let reference = hktan.reference.as_deref()?;
    let dialog = bank.server.dialogs.get_mut(&request.dialog)?;
    if dialog.pending.as_ref().is_some_and(|pending| pending.reference == reference) {
        return dialog.pending.take();
    }
    let index = bank.server.detached.iter().position(|pending| pending.reference == reference)?;
    Some(bank.server.detached.remove(index))
}

/// The order waiting in a dialog that ended (dialog end, a refused
/// message, the bank's timeout), if it still waits for its authorisation.
///
/// An order the user approved on the other device
/// ([`MockBank::approve`](crate::bank::MockBank::approve)) is executed all
/// the same: the mock bank models a bank that executes on the approval, not
/// on the next status request. Whether real banks do is not specified
/// [PINTAN B.4.2.2], which is why a client must treat a decoupled order it
/// stopped polling for as in doubt.
pub(crate) fn dialog_gone(bank: &mut Bank, dialog: Option<MockDialog>) -> Option<Pending> {
    let dialog = dialog?;
    let pending = dialog.pending?;
    let Work::Order { transaction, segment, marks } = &pending.work else { return None };
    let decoupled =
        bank.scenario.method(dialog.method).is_some_and(|method| matches!(method.flow, TanFlow::Decoupled(_)));
    if decoupled && bank.approved {
        let mut answer = Answer::default();
        // Nobody reads this answer: the dialog is gone.
        let _ = orders::run(bank, *transaction, segment, &mut answer, 0, marks);
        return None;
    }
    Some(pending)
}

/// Whether the user approved on the other device by now.
fn approved(bank: &Bank, pending: &Pending, request: &Request<'_>) -> bool {
    let method = request.signature.as_ref().and_then(|signature| bank.scenario.method(signature.method));
    let after = match method.map(|method| &method.flow) {
        Some(TanFlow::Decoupled(plan)) => plan.approve_after_polls,
        _ => 0,
    };
    bank.approved || pending.polls >= after
}

/// A wrong TAN: an order is declined and the dialog goes on (9941); a login
/// ends with it.
fn wrong_tan(bank: &mut Bank, request: &Request<'_>, hktan: &Hktan, pending: Pending) -> Answer {
    let code = Code::new(9941, "TAN ungültig.");
    match pending.work {
        Work::Opening(_) => {
            bank.server.dialogs.remove(&request.dialog);
            refused(Refusal::because(hktan.number, code))
        }
        Work::Order { .. } => {
            let mut answer = Answer::default();
            answer.message(9050, "Die Nachricht enthält Fehler.");
            answer.segment_code(hktan.number, code);
            answer
        }
    }
}

fn put_back(bank: &mut Bank, request: &Request<'_>, pending: Pending) {
    if let Some(dialog) = bank.server.dialogs.get_mut(&request.dialog) {
        dialog.pending = Some(pending);
    }
}

/// `HITAN` for the answer to process 2 or S: the order reference, and the
/// filler `nochallenge` while an approval is still pending.
fn hitan(process: TanProcess, reference: &str, pending: bool) -> Result<HitanV7, EncodeError> {
    let challenge = pending.then(|| text("nochallenge")).transpose()?;
    Ok(HitanV7 {
        process,
        order_hash: None,
        order_reference: Some(token(reference)?),
        challenge,
        challenge_hhd_uc: None,
        valid_until: None,
        medium: None,
    })
}
