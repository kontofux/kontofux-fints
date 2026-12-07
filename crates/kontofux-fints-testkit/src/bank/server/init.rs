//! Dialog initialisation at the mock bank: anonymous (Formals C.5),
//! authenticated (Formals C.3, PINTAN B.4.3) and synchronisation (Formals
//! C.8), with the bank parameter data, the user parameter data and, where
//! the scenario asks for it, strong customer authentication of the login.

use kontofux_fints::types::{CustomerId, SegmentId, TanMethodId};
use kontofux_fints::v3::segment::admin::{HikimV2, SyncMode};
use kontofux_fints::v3::segment::element::{An, Txt};
use kontofux_fints::v3::segment::pintan::HktabV5;
use kontofux_fints::v3::segment::{EncodeError, HisynV4, HkidnV2, HksynV3, HkvvbV3, Segment};
use kontofux_fints::v3::wire::SegmentBuf;

use super::parameters::{self, BPD_VERSION, UPD_VERSION};
use super::reply::{Answer, Code, deferred};
use super::request::{Request, decode};
use super::{MockDialog, Pending, Refusal, Response, Work, abort, frame, orders, sca};
use crate::bank::Bank;
use crate::bank::rah::keys as rah_keys;
use crate::bank::rah::server::{self as rah_server, RahDialog};
use crate::bank::transaction::{Sca, Transaction};

/// The customer id of an anonymous dialog (Formals C.5.1).
const ANONYMOUS: &str = "9999999999";

/// What the answer to an initialisation contains besides the codes of
/// strong customer authentication; kept while the login waits for it.
#[derive(Debug, Clone)]
pub(crate) struct Opening {
    send_bpd: bool,
    send_upd: bool,
    authenticated: bool,
    /// The request had `HKSYN`: a new system id.
    sync: Option<u16>,
    /// The request had `HKTAB`: the TAN media dialog (PINTAN B.4.3.1.3).
    media: Option<(u16, SegmentBuf)>,
    vvb: u16,
    /// What `HKSYN` asks for (Formals C.8.1.2).
    sync_mode: SyncMode,
    /// The request came in a RAH-10 envelope (HBCI B.5): no PIN, no TAN.
    rah: bool,
    /// The `HKISA` that name an older encryption key of the bank than its
    /// current one (HBCI B.3.1.1.3).
    announce: Vec<u16>,
}

/// Answers the first message of a dialog.
pub(crate) fn open(bank: &mut Bank, request: &Request<'_>) -> Result<Response, EncodeError> {
    if let Some(response) = rah_server::opening(bank, request)? {
        return Ok(response);
    }
    let dialog = bank.server.dialog_id();
    let frame = frame(request, &dialog)?;
    let Some((customer, mut opening)) = opening(request) else {
        return Ok(abort(frame, Refusal::dialog_ended("Dialog abgebrochen: unbekannter Aufbau.")));
    };
    opening.announce = rah_keys::outdated(bank, request);
    if !opening.authenticated {
        return anonymous_open(bank, request, opening, frame, dialog);
    }
    let isolated = isolated(request);
    let method = match authenticate(bank, request, &customer, opening.vvb, isolated) {
        Ok(method) => method,
        Err(refusal) => {
            if !opening.rah && check_pin(&bank.services.pin, request).is_some() {
                bank.ledger.refused_pins += 1;
            }
            return Ok(abort(frame, refusal));
        }
    };
    bank.ledger.dialogs_opened += 1;
    bank.ledger.tan_methods_used.push(method);
    let one_step = !method.is_two_step() && !opening.rah;
    if one_step && opening.sync.is_some() && bank.scenario.login_sca == Sca::Required {
        return Ok(refuse_weak_authentication(bank, frame, &opening));
    }
    if one_step {
        // [PINTAN B.4.3.1] a dialog with function 999 learns the methods; it
        // gets no UPD.
        opening.send_upd = opening.sync.is_some();
    }
    let mut answer = Answer::default();
    if !opening.rah {
        pin_state(bank, &mut opening, &mut answer, isolated);
    }
    let sca = sca::login(bank, request, &mut answer, &opening)?;
    let pending = match sca {
        Some(pending) => Some(pending),
        None => {
            deliver(bank, &opening, &mut answer, None)?;
            None
        }
    };
    let rah = opening.rah.then(RahDialog::default);
    let dialog_state = MockDialog { next: 2, anonymous: false, method, pending, payee: None, isolated, rah };
    bank.server.dialogs.insert(dialog, dialog_state);
    Ok(Response { answer, frame })
}

/// The PIN/TAN management transactions that a dialog of their own admits
/// without strong customer authentication [PINTAN B.4.3.1].
const MANAGEMENT: [Transaction; 12] = [
    Transaction::ChangePin,
    Transaction::UnlockPin,
    Transaction::LockPin,
    Transaction::TanMedia,
    Transaction::ActivateTanGenerator,
    Transaction::SynchronizeTanGenerator,
    Transaction::RegisterMobile,
    Transaction::RegisterMobileSecond,
    Transaction::ActivateMobile,
    Transaction::ChangeMobile,
    Transaction::ChangeMobileSecond,
    Transaction::RemoveTanMedium,
];

/// The management transaction an initialisation's `HKTAN` names, if it
/// names one: the dialog is that transaction's alone [PINTAN B.4.3.1]. The
/// TAN media dialog (`HKTAB` in the initialisation itself) is not
/// restricted.
fn isolated(request: &Request<'_>) -> Option<SegmentId> {
    let named = sca::hktan(request)?.segment?;
    let management = MANAGEMENT.iter().any(|transaction| transaction.segment() == named);
    (management && named != HktabV5::ID).then_some(named)
}

/// What the state of the PIN and the TAN generator adds to the answer of a
/// login: 3916 where the PIN must be changed, without UPD [PINTAN
/// B.4.3.1.2]; 3931 while the generator is out of step [PINTAN B.4.3.1.4];
/// the scenario's warnings.
fn pin_state(bank: &Bank, opening: &mut Opening, answer: &mut Answer, isolated: Option<SegmentId>) {
    if bank.services.pin_change_required && isolated.is_none() {
        opening.send_upd = false;
        answer.message(3916, "PIN muss zwangsweise geändert werden.");
    }
    if bank.services.generator_out_of_sync {
        answer.message(3931, "TAN-Generator gesperrt, Synchronisierung erforderlich.");
    }
    for (code, text) in &bank.scenario.services.login_warnings {
        answer.message(code.get(), text);
    }
}

/// What the initialisation asks for, and the customer it names; `None`
/// for a message without readable `HKIDN` and `HKVVB` (Formals C.3.1).
fn opening(request: &Request<'_>) -> Option<(CustomerId, Opening)> {
    let (hkidn, vvb) = (request.find(HkidnV2::ID)?, request.find(HkvvbV3::ID)?);
    let vvb_number = vvb.head().number;
    let (hkidn, hkvvb) = (decode::<HkidnV2>(hkidn).ok()?, decode::<HkvvbV3>(vvb).ok()?);
    let anonymous = hkidn.customer.as_str() == ANONYMOUS;
    let opening = Opening {
        send_bpd: hkvvb.bpd_version.get() < u64::from(BPD_VERSION),
        send_upd: !anonymous && hkvvb.upd_version.get() != u64::from(UPD_VERSION),
        authenticated: !anonymous,
        sync: request.find(HksynV3::ID).map(|segment| segment.head().number),
        sync_mode: request
            .find(HksynV3::ID)
            .and_then(|segment| decode::<HksynV3>(segment).ok())
            .map_or(SyncMode::NewSystemId, |hksyn| hksyn.mode),
        rah: request.rah.is_some(),
        announce: Vec::new(),
        media: request.find(HktabV5::ID).map(|segment| (segment.head().number, segment.to_owned_segment())),
        vvb: vvb_number,
    };
    Some((hkidn.customer, opening))
}

/// Checks user, PIN and TAN method of an authenticated initialisation;
/// the method the dialog uses, or why the bank refuses it.
fn authenticate(
    bank: &Bank,
    request: &Request<'_>,
    customer: &CustomerId,
    vvb: u16,
    isolated: Option<SegmentId>,
) -> Result<TanMethodId, Refusal> {
    let scenario = &bank.scenario;
    if customer.as_str() != scenario.user.as_str() {
        return Err(Refusal::because(hkidn_number(request), Code::new(9010, "Benutzer unbekannt.")));
    }
    if request.rah.is_some() {
        // The signature authenticates (HBCI B.1.1), checked before.
        return Ok(TanMethodId::ONE_STEP);
    }
    if let Some(refusal) = check_pin(&bank.services.pin, request) {
        return Err(refusal);
    }
    // [PINTAN C.2.3] a locked PIN opens nothing but the dialog that lifts
    // the lock (and, in the test bank, the synchronisation of the setup).
    let synchronising = request.find(HksynV3::ID).is_some();
    if bank.services.pin_locked && !synchronising && isolated != Some(Transaction::UnlockPin.segment()) {
        let tail = request.signature.as_ref().map_or(hkidn_number(request), |signature| signature.tail);
        return Err(Refusal::because(tail, Code::new(9930, "PIN gesperrt.")));
    }
    let method = request.signature.as_ref().map_or(TanMethodId::ONE_STEP, |signature| signature.method);
    if !parameters::knows_method(scenario, method) {
        return Err(Refusal::because(vvb, Code::new(9955, "TAN-Verfahren nicht zugelassen.")));
    }
    Ok(method)
}

fn anonymous_open(
    bank: &mut Bank,
    request: &Request<'_>,
    opening: Opening,
    frame: super::reply::Frame,
    dialog: String,
) -> Result<Response, EncodeError> {
    if !bank.scenario.anonymous_dialogs {
        let refusal = Refusal::because(hkidn_number(request), Code::new(9010, "Anonymer Zugang nicht unterstützt."));
        return Ok(abort(frame, refusal));
    }
    bank.ledger.dialogs_opened += 1;
    bank.ledger.anonymous_dialogs += 1;
    let mut answer = Answer::default();
    if let Some(hktan) = sca::process_four(request) {
        answer.segment(hktan, 3076, "Keine starke Authentifizierung erforderlich.");
    }
    deliver(bank, &opening, &mut answer, None)?;
    bank.server.dialogs.insert(
        dialog,
        MockDialog {
            next: 2,
            anonymous: true,
            method: TanMethodId::ONE_STEP,
            pending: None,
            payee: None,
            isolated: None,
            rah: None,
        },
    );
    Ok(Response { answer, frame })
}

/// [PINTAN B.4.3.1] a bank that no longer allows a login without strong
/// authentication refuses it (9075, Codes B.4); the answer names the
/// methods allowed for the user (3920) and brings the parameter data.
fn refuse_weak_authentication(bank: &mut Bank, frame: super::reply::Frame, opening: &Opening) -> Response {
    let mut answer = Answer::default();
    answer.message(9075, "Dialog abgebrochen - starke Authentifizierung erforderlich.");
    if bank.scenario.announce_methods {
        let methods = Code::new(3920, "Zugelassene Zwei-Schritt-Verfahren für den Benutzer.")
            .parameters(parameters::allowed_methods(&bank.scenario));
        answer.segment_code(opening.vvb, methods);
    }
    if opening.send_bpd {
        if let Ok(segments) = parameters::bank_parameters(&bank.scenario, opening.vvb) {
            answer.extend(segments);
        }
    }
    Response { answer, frame }
}

/// Completes an initialisation: parameter data, allowed methods, system id,
/// TAN media. `reference` replaces the request's segment numbers after a
/// strong authentication: everything then refers to the `HKTAN` that
/// completed it.
pub(crate) fn deliver(
    bank: &mut Bank,
    opening: &Opening,
    answer: &mut Answer,
    reference: Option<u16>,
) -> Result<(), EncodeError> {
    let at = |number: u16| reference.unwrap_or(number);
    let vvb = at(opening.vvb);
    if opening.send_bpd {
        answer.segment(vvb, 3050, "BPD nicht mehr aktuell, aktuelle Version enthalten.");
    }
    if opening.send_upd {
        answer.segment(vvb, 3050, "UPD nicht mehr aktuell, aktuelle Version enthalten.");
    }
    answer.segment(vvb, 20, "Auftrag ausgeführt.");
    if opening.rah {
        rah_keys::announce(bank, &opening.announce, answer)?;
    }
    if opening.authenticated && !opening.rah && bank.scenario.announce_methods {
        let methods = Code::new(3920, "Zugelassene Zwei-Schritt-Verfahren für den Benutzer.")
            .parameters(parameters::allowed_methods(&bank.scenario));
        answer.segment_code(vvb, methods);
    }
    if opening.authenticated {
        for (subject, text) in &bank.scenario.bank_messages {
            let subject = An::new(subject).map_err(|_| EncodeError::Invalid { field: "subject" })?;
            let text = Txt::new(text).map_err(|_| EncodeError::Invalid { field: "text" })?;
            answer.data(deferred(HikimV2 { subject, text }, None));
        }
    }
    if opening.send_bpd {
        answer.extend(parameters::bank_parameters(&bank.scenario, vvb)?);
    }
    if opening.send_upd {
        answer.extend(parameters::user_parameters(&bank.scenario, vvb)?);
    }
    if let Some(number) = opening.sync {
        let hisyn = match opening.sync_mode {
            SyncMode::SignatureId => rah_keys::signature_id_answer(bank)?,
            _ => {
                let system_id = Some(system_id(bank)?);
                HisynV4 { system_id, message_number: None, signature_id: None, signature_id_ds: None }
            }
        };
        answer.segment(at(number), 20, "Auftrag ausgeführt.");
        answer.data(deferred(hisyn, Some(at(number))));
    }
    if let Some((number, segment)) = &opening.media {
        orders::run(bank, Transaction::TanMedia, segment, answer, at(*number), &super::Marks::default())?;
    }
    Ok(())
}

fn system_id(bank: &mut Bank) -> Result<kontofux_fints::types::SystemId, EncodeError> {
    bank.ledger.system_ids_issued += 1;
    let id = format!("SYSID{:04}", bank.ledger.system_ids_issued);
    kontofux_fints::types::SystemId::new(&id).map_err(|_| EncodeError::Invalid { field: "system_id" })
}

/// Checks the PIN of a signed message against `pin`, the one the bank
/// accepts now: a wrong one ends the dialog with 9942 for the PIN in the
/// signature tail (element 4, group element 1).
pub(crate) fn check_pin(pin: &str, request: &Request<'_>) -> Option<Refusal> {
    let Some(signature) = &request.signature else {
        return Some(Refusal::dialog_ended("Dialog abgebrochen: Signatur fehlt."));
    };
    if signature.pin.matches(pin) {
        return None;
    }
    let element = kontofux_fints::types::ElementRef { element: 4, group_element: Some(1) };
    Some(Refusal::because(signature.tail, Code::new(9942, "PIN ungültig.").element(element)))
}

fn hkidn_number(request: &Request<'_>) -> u16 {
    request.find(HkidnV2::ID).map_or(3, |segment| segment.head().number)
}

/// The authorised segment that makes an initialisation exempt from strong
/// authentication: the TAN media dialog (PINTAN B.4.3.1.3) and the dialog
/// of a PIN/TAN management transaction (PINTAN B.4.3.1).
pub(crate) fn exempt(segment: Option<SegmentId>) -> bool {
    segment.is_some_and(|segment| MANAGEMENT.iter().any(|transaction| transaction.segment() == segment))
}

impl Opening {
    /// Whether the initialisation synchronises (`HKSYN`).
    pub(crate) fn synchronises(&self) -> bool {
        self.sync.is_some()
    }

    /// The pending login.
    pub(crate) fn pending(self, reference: String) -> Pending {
        Pending { reference, polls: 0, work: Work::Opening(self) }
    }
}
