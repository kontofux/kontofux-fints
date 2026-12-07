//! The key-management messages of RAH-10 (HBCI B.6.2) and the key
//! requests of a dialog initialisation (Formals C.3.1.4).

use super::{Body, Built, Step, plain, sealed, sent, sent_in};
use crate::dialog::handle::DialogContext;
use crate::dialog::segments::{ANONYMOUS_CUSTOMER, HKIDN, hkidn, hkvvb, invalid, new_dialog};
use crate::dialog::{Authenticated, Dialog};
use crate::env::Env;
use crate::error::Error;
use crate::rah::{KeyId, KeyRole, LockReason, MediumError, PublicKey, SecurityMedium, UserKey};
use crate::security::{Credentials, Sealing, SecurityError, SecurityMethod, heads};
use crate::setup::Setup;
use crate::state::AccessState;
use crate::types::{BankCode, CustomerId, TanMethodId, UserId};
use crate::v3::segment::Segment;
use crate::v3::segment::admin::SystemStatus;
use crate::v3::segment::element::Bin;
use crate::v3::segment::security::{
    AlgorithmCode, HkisaV3, HksakV3, HksspV3, KeyFunction, KeyKind, KeyMessageRelation, KeyName, Profile,
    PublicKeyGroup, PublicKeyUsage, RevocationReason, SecurityMethodCode,
};

/// The user id of the bank's key names while the customer knows none
/// (HBCI B.6.2.2: "für die Benutzerkennung der Standardwert '999'").
const UNKNOWN_HOLDER: &str = "999";

/// `HKISA` for each key of the bank the medium knows, the signing key
/// first: every initialisation of a RAH dialog names the bank's keys it
/// uses, and the bank answers with newer ones if it has them (Formals
/// C.3.1.4; HBCI B.6.1.2, B.3.1.1.3).
pub(super) fn current_bank_keys(medium: &SecurityMedium, bank: &BankCode) -> Result<Vec<HkisaV3>, Error> {
    let keys = medium.bank_keys().ok_or(Error::Security(SecurityError::NoBankKeys))?;
    let signing = keys.signing().map(|key| (KeyKind::Signing, key));
    let named = signing.into_iter().chain([(KeyKind::Encryption, keys.encryption())]);
    named.map(|(kind, key)| hkisa(bank, key.holder().clone(), kind, key.id())).collect()
}

/// The first request of the bank's keys (HBCI B.6.2.2 a); Formals I.2.6):
/// `HKIDN` of the anonymous dialog (Formals C.5.1), `HKVVB`, and `HKISA` for
/// the signing and the encryption key with user id, number and version
/// `999`, "stets alle Schlüssel eines Sicherheitsprofils … auch wenn das
/// Kreditinstitut nicht signiert". Neither signed nor encrypted.
pub(crate) fn bank_key_request(setup: &Setup, state: &AccessState, env: &Env<'_>) -> Result<Built, Error> {
    let context = Box::new(DialogContext::new(setup, state, None));
    let mut body = Body::new(2);
    let customer = CustomerId::new(ANONYMOUS_CUSTOMER).map_err(|_| invalid("customer"))?;
    body.push(&hkidn(setup.bank(), customer, None, SystemStatus::NotRequired)?)?;
    body.push(&hkvvb(setup, state, env.now.date(), false)?)?;
    let unknown = UserId::new(UNKNOWN_HOLDER).map_err(|_| invalid("key name"))?;
    let mut parts = Vec::new();
    for kind in [KeyKind::Signing, KeyKind::Encryption] {
        parts.push(body.push(&hkisa(setup.bank(), unknown.clone(), kind, KeyId::CURRENT)?)?);
    }
    let request = plain(new_dialog()?, 1, &body)?;
    let mut sent = sent(context, Step::Init, TanMethodId::ONE_STEP, None, HKIDN);
    sent.anonymous = true;
    sent.parts = parts;
    sent.mechanism = SecurityMethod::Rah;
    Ok(Built { request, sent })
}

/// The first submission of the user's keys (HBCI B.6.2.3 a); Formals
/// I.2.7), in place of an initialisation: `HKIDN` with the system id, `0`
/// before a synchronisation, and `HKSAK` for the signing and the encryption
/// key; signed with the new signing key and encrypted.
pub(crate) fn key_submission(
    setup: &Setup,
    state: &AccessState,
    medium: &SecurityMedium,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    let context = Box::new(DialogContext::new(setup, state, state.system_id().cloned()));
    let mut body = Body::sealed(Sealing::Signed);
    let customer = setup.access().customer().clone();
    body.push(&hkidn(setup.bank(), customer, context.system_id.clone(), SystemStatus::Required)?)?;
    let mut parts = Vec::new();
    for role in KeyRole::ALL {
        parts.push(body.push(&hksak(setup.bank(), setup.access().user(), role, &medium.user_key(role))?)?);
    }
    let request = sealed(&context, &new_dialog()?, 1, credentials, TanMethodId::ONE_STEP, None, env, &body)?;
    let mut sent = sent(context, Step::Init, TanMethodId::ONE_STEP, None, HKIDN);
    sent.parts = parts;
    sent.signature_tail = Some(body.next);
    sent.mechanism = SecurityMethod::Rah;
    Ok(Built { request, sent })
}

/// The change of the user's keys to those staged on the medium (HBCI
/// B.6.2.1 a)): `HKSAK` for each staged key, signing key first, signed with
/// the current signing key.
pub(crate) fn key_change(
    dialog: &Dialog<Authenticated>,
    medium: &SecurityMedium,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    super::super::procedure::check_dialog(dialog, credentials)?;
    let staged: Vec<_> =
        KeyRole::ALL.into_iter().filter_map(|role| medium.staged_key(role).map(|key| (role, key))).collect();
    if staged.is_empty() {
        return Err(Error::Security(SecurityError::Medium(MediumError::NothingStaged)));
    }
    let mut body = Body::sealed(Sealing::Signed);
    let mut parts = Vec::new();
    for (role, key) in &staged {
        parts.push(body.push(&hksak(dialog.context.owner.bank(), dialog.context.owner.user(), *role, key)?)?);
    }
    let request =
        sealed(&dialog.context, &dialog.id, dialog.next_message, credentials, dialog.method, None, env, &body)?;
    let mut sent = sent_in(dialog, Step::Execute, None, HksakV3::ID);
    sent.parts = parts;
    sent.signature_tail = Some(body.next);
    sent.mechanism = SecurityMethod::Rah;
    Ok(Built { request, sent })
}

/// The lock of all the user's keys (HBCI B.6.2.4 a); B.6.1.4): `HKSSP`
/// naming the current signing key, signed and encrypted. The bank confirms
/// a lock in clear text, signed (Formals C.1.3, I.2.8).
pub(crate) fn key_lock(
    dialog: &Dialog<Authenticated>,
    reason: LockReason,
    medium: &SecurityMedium,
    credentials: &Credentials,
    env: &mut Env<'_>,
) -> Result<Built, Error> {
    super::super::procedure::check_dialog(dialog, credentials)?;
    let owner = &dialog.context.owner;
    let signing = medium.user_key(KeyRole::Signing).id();
    let lock = HksspV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::Revocation,
        profile: profile()?,
        key: key_name(owner.bank(), owner.user().clone(), KeyKind::Signing, signing)?,
        reason: match reason {
            LockReason::Compromised => RevocationReason::Compromised,
            LockReason::SuspectedCompromise => RevocationReason::SuspectedCompromise,
            LockReason::Other => RevocationReason::OtherReasons,
        },
        timestamp: None,
        certificate: None,
    };
    let mut body = Body::sealed(Sealing::Signed);
    let number = body.push(&lock)?;
    let request =
        sealed(&dialog.context, &dialog.id, dialog.next_message, credentials, dialog.method, None, env, &body)?;
    let mut sent = sent_in(dialog, Step::Execute, None, HksspV3::ID);
    sent.parts = vec![number];
    sent.signature_tail = Some(body.next);
    sent.mechanism = SecurityMethod::Rah;
    sent.clear_answer = true;
    Ok(Built { request, sent })
}

/// `HKISA` for the bank's key `kind` named `holder`, `id` (HBCI B.6.1.2).
fn hkisa(bank: &BankCode, holder: UserId, kind: KeyKind, id: KeyId) -> Result<HkisaV3, Error> {
    Ok(HkisaV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::StatusRequest,
        profile: profile()?,
        key: key_name(bank, holder, kind, id)?,
        certificate: None,
    })
}

/// `HKSAK` for the user's key `key` of `role` (HBCI B.6.1.1): its name and
/// its public half.
fn hksak(bank: &BankCode, user: &UserId, role: KeyRole, key: &UserKey) -> Result<HksakV3, Error> {
    Ok(HksakV3 {
        relation: KeyMessageRelation::ExpectsAnswer,
        function: KeyFunction::Replacement,
        profile: profile()?,
        key: key_name(bank, user.clone(), role.kind(), key.id())?,
        public_key: public_key_group(role, key.public_key())?,
        certificate: None,
    })
}

/// "Öffentlicher Schlüssel" of RAH-10 (HBCI D; B.1.5): a signing key with
/// PSS (`19`), an encryption key with mode `2`; RSA (`10`), modulus (`12`)
/// and exponent (`13`) without leading zero bytes.
pub(crate) fn public_key_group(role: KeyRole, key: &PublicKey) -> Result<PublicKeyGroup, Error> {
    let (usage, mode) = match role {
        KeyRole::Signing => (PublicKeyUsage::Signing, 19),
        KeyRole::Encryption => (PublicKeyUsage::Encryption, 2),
    };
    Ok(PublicKeyGroup {
        usage,
        mode: AlgorithmCode::fixed(mode),
        algorithm: AlgorithmCode::fixed(10),
        modulus: Bin::new(key.modulus().to_vec()).map_err(|_| invalid("modulus"))?,
        modulus_kind: AlgorithmCode::fixed(12),
        exponent: Bin::new(key.exponent().to_vec()).map_err(|_| invalid("exponent"))?,
        exponent_kind: AlgorithmCode::fixed(13),
    })
}

/// `RAH:10` (HBCI B.1.5).
fn profile() -> Result<Profile, Error> {
    Ok(heads::profile(SecurityMethodCode::Rah, 10)?)
}

/// `<country>:<bank code>:<holder>:<kind>:<number>:<version>` (HBCI D
/// "Schlüsselname").
fn key_name(bank: &BankCode, holder: UserId, kind: KeyKind, id: KeyId) -> Result<KeyName, Error> {
    Ok(heads::key_name(bank, holder, kind, id.number(), id.version())?)
}
