//! Key management with RAH-10 (HBCI B.6.2): the key-management messages,
//! each a flow of its own, because the specification lets them travel only
//! in "separate Nachrichten" and not as orders of a dialog.
//!
//! | Message | Starts with | Signed / encrypted | Then |
//! |---|---|---|---|
//! | first request of the bank's keys (B.6.2.2) | [`Dialog::request_bank_keys`] | no / no | [`Dialog::end`] of the anonymous dialog, unsigned |
//! | first submission of the user's keys (B.6.2.3) | [`Dialog::submit_keys`] | yes / yes | [`Dialog::end`]: encrypted, not signed (Formals I.2.7) |
//! | signature-id synchronisation (Formals C.8) | [`Dialog::synchronize_signature_id`] | yes, reserved id / yes | [`Dialog::end`], with the reserved id too |
//! | key change (B.6.2.1) | [`Dialog::change_keys`] in an open dialog | old key / yes | further orders or [`Dialog::end`] with the new key |
//! | probe of a key change (B.6.2.1 Hinweis) | [`Dialog::probe_key_change`] | staged key, reserved id / yes | [`Dialog::end`], with the reserved id too |
//! | lock (B.6.2.4) | [`Dialog::lock_keys`] in an open dialog | yes / yes | [`Dialog::end`]: encrypted, not signed; the bank answers in clear text, signed |
//!
//! The dialog value remembers what its end must look like, so ending one is
//! the same call as always. None of these flows suspends for the user: RAH
//! has no TAN, the signature is the authentication (HBCI B.1.1).
//!
//! The whole signature-id synchronisation dialog carries the reserved id,
//! its end included: the medium's counter then stands exactly above the
//! bank's highest id, for the next dialog's first signature (Formals C.8:
//! "Für zukünftige Signaturen ist dann der höchste aller zurückgemeldeten
//! Werte inkrementiert um 1 zu verwenden").
//!
//! Keys the bank announces in the answer to a dialog initialisation
//! (`HIISA`, HBCI B.3.1.1.3) are adopted when the answer was verified with
//! the bank's trusted signing key; a bank without signing key cannot vouch
//! for new keys, which then wait for the user and the bank's letter.

mod settle;

use std::convert::Infallible;
use std::marker::PhantomData;

pub use self::settle::KeyCx;
pub(crate) use self::settle::adopt_announced;

use super::build::{self, Built, Opening};
use super::entry::check_access;
use super::plan::Plan;
use super::segments::HKIDN;
use super::transmit::{Exchange, Origin};
use super::{Anonymous, Authenticated, Dialog, Flow, Progress, Refused, Transmit, answer};
use crate::env::Env;
use crate::error::{Error, NotOffered};
use crate::feedback::Reply;
use crate::rah::{
    FetchedBankKeys, KeyRole, KeysChanged, KeysLocked, KeysSubmitted, LockReason, MediumError, SecurityMedium,
    SignatureId,
};
use crate::sealed;
use crate::security::{Credentials, Sealing, SecurityError};
use crate::setup::Setup;
use crate::state::AccessState;
use crate::types::TanMethodId;
use crate::v3::segment::admin::SyncMode;
use crate::v3::segment::security::HksakV3;
use crate::v3::segment::{HksynV3, Segment};

/// A key-management message of an authenticated dialog, as a type: what its
/// answer yields. Sealed.
pub trait KeyManagement: sealed::Sealed {
    /// The result of the bank's answer.
    type Output;

    /// Reads the result from the bank's answer and applies it to the medium
    /// and the dialog.
    ///
    /// The engine's side of the message; not callable from outside.
    #[doc(hidden)]
    fn outcome(cx: &mut KeyCx<'_, '_>) -> Result<Self::Output, Error>;
}

/// The first submission of the user's keys (HBCI B.6.2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitKeys {}

/// A signature-id synchronisation (Formals C.8, mode 2): yields the highest
/// signature id the bank has seen (`None` if it has seen none), and raises
/// the medium's counter above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncSignatureId {}

/// A change of the user's keys to the medium's staged keys (HBCI B.6.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKeys {}

/// A lock of all the user's keys (HBCI B.6.2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockKeys {}

/// A dialog opened with the staged signing key, to find out whether the
/// bank took a key change whose answer did not arrive (HBCI B.6.2.1
/// Hinweis): accepted, the staged keys become current.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeKeyChange {}

impl sealed::Sealed for SubmitKeys {}
impl sealed::Sealed for SyncSignatureId {}
impl sealed::Sealed for ChangeKeys {}
impl sealed::Sealed for LockKeys {}
impl sealed::Sealed for ProbeKeyChange {}

impl KeyManagement for SubmitKeys {
    type Output = KeysSubmitted;

    fn outcome(cx: &mut KeyCx<'_, '_>) -> Result<KeysSubmitted, Error> {
        Ok(cx.submitted())
    }
}

impl KeyManagement for SyncSignatureId {
    type Output = Option<SignatureId>;

    fn outcome(cx: &mut KeyCx<'_, '_>) -> Result<Option<SignatureId>, Error> {
        cx.highest_signature_id()
    }
}

impl KeyManagement for ChangeKeys {
    type Output = KeysChanged;

    fn outcome(cx: &mut KeyCx<'_, '_>) -> Result<KeysChanged, Error> {
        cx.changed()
    }
}

impl KeyManagement for ProbeKeyChange {
    type Output = KeysChanged;

    fn outcome(cx: &mut KeyCx<'_, '_>) -> Result<KeysChanged, Error> {
        cx.adopted()
    }
}

impl KeyManagement for LockKeys {
    type Output = KeysLocked;

    fn outcome(cx: &mut KeyCx<'_, '_>) -> Result<KeysLocked, Error> {
        cx.locked()
    }
}

/// The flow of the first request of the bank's keys: an anonymous dialog
/// whose initialisation asks for the keys (HBCI B.6.2.2).
#[derive(Debug)]
pub enum FetchKeys {}

/// The answer to the first request of the bank's keys.
#[derive(Debug)]
#[non_exhaustive]
pub struct KeysFetched {
    /// The anonymous dialog, to be ended (HBCI B.6.2.2: "Der Dialog ist vom
    /// Kunden nach Erhalt der Antwortnachricht mit einer
    /// Dialogendenachricht zu beendigen").
    pub dialog: Dialog<Anonymous>,
    /// The keys, not trusted yet, and what the bank said.
    pub reply: Reply<FetchedBankKeys>,
}

/// The flow of the key-management message `K` of an authenticated dialog.
#[derive(Debug)]
pub struct KeyFlow<K: KeyManagement> {
    message: PhantomData<fn() -> K>,
}

/// The answer to a key-management message.
#[derive(Debug)]
#[non_exhaustive]
pub struct KeyDone<K: KeyManagement> {
    /// The dialog, still open: to be ended, or after a key change used
    /// further with the new keys.
    pub dialog: Dialog<Authenticated>,
    /// The result and what the bank said. A refusal of the bank is an
    /// [`Error::Rejected`] of `receive`: key management has nothing to keep
    /// open after a refusal.
    pub reply: Reply<K::Output>,
}

impl sealed::Sealed for FetchKeys {}
impl<K: KeyManagement> sealed::Sealed for KeyFlow<K> {}

impl Flow for FetchKeys {
    type Challenge = Infallible;
    type Done = KeysFetched;
    type Keys<'k> = ();

    fn settle(
        exchange: Exchange,
        response: &[u8],
        _keys: (),
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error> {
        let sent = exchange.sent;
        let received = answer::receive(response, &sent, None)?;
        let answer = answer::read(&received, &sent, state)?;
        let fetched = settle::fetched(&answer, &sent)?;
        let reply = answer.reply(fetched, &sent, &sent.parts);
        let dialog = super::settle::opened(&answer, &sent);
        Ok(Progress::Done(KeysFetched { dialog, reply }))
    }
}

impl<K: KeyManagement> Flow for KeyFlow<K> {
    type Challenge = Infallible;
    type Done = KeyDone<K>;
    type Keys<'k> = &'k Credentials;

    fn settle(
        exchange: Exchange,
        response: &[u8],
        credentials: &Credentials,
        state: &mut AccessState,
    ) -> Result<Progress<Self>, Error> {
        let medium = medium(credentials)?;
        let Exchange { sent, origin } = exchange;
        let received = answer::receive(response, &sent, Some(credentials))?;
        let answer = answer::read(&received, &sent, state)?;
        settle::check_accepted(&answer, &sent)?;
        let mut dialog = match origin {
            Origin::Dialog(dialog) => dialog.advanced(),
            Origin::Fresh | Origin::Answer(_) => {
                adopt_announced(&answer, &sent, credentials);
                super::settle::opened(&answer, &sent)
            }
        };
        let value = K::outcome(&mut KeyCx::new(&answer, &sent, medium, &mut dialog))?;
        let reply = answer.reply(value, &sent, &sent.parts);
        Ok(Progress::Done(KeyDone { dialog, reply }))
    }
}

/// The medium of key credentials; key management needs one.
fn medium(credentials: &Credentials) -> Result<&SecurityMedium, Error> {
    match credentials.rah_medium() {
        Some(medium) => Ok(medium),
        None => Err(Error::NotOffered(NotOffered::NotAllowed {
            segment: HksakV3::ID,
            what: "key management with PIN/TAN credentials",
        })),
    }
}

/// A request built for a key flow, as it goes on the wire.
fn transmit<F: Flow>(built: Built, origin: Origin) -> Transmit<F> {
    Transmit::new(built.request, built.sent, origin, None)
}

impl Dialog<Anonymous> {
    /// Builds the first request of the bank's public keys (HBCI B.6.2.2):
    /// in place of an anonymous initialisation, `HKIDN` as in the anonymous
    /// dialog (Formals C.5), `HKVVB` (the answer brings the bank parameter
    /// data) and `HKISA` for the bank's encryption key and its signing key,
    /// with user id, number and version `999`. Neither signed nor
    /// encrypted.
    pub fn request_bank_keys(
        setup: &Setup,
        state: &AccessState,
        env: &mut Env<'_>,
    ) -> Result<Transmit<FetchKeys>, Error> {
        check_access(setup, state)?;
        Ok(transmit(build::bank_key_request(setup, state, env)?, Origin::Fresh))
    }
}

impl Dialog<Authenticated> {
    /// Builds the first submission of the user's keys (HBCI B.6.2.3), in
    /// place of a dialog initialisation: `HKIDN` with the system id or `0`
    /// and `HKSAK` for the signing and the encryption key of the medium in
    /// `credentials`, signed with the new signing key and encrypted for the
    /// bank's verified encryption key.
    ///
    /// Fails before any I/O with [`SecurityError::NoBankKeys`](crate::security::SecurityError::NoBankKeys)
    /// if the medium has no verified bank keys.
    pub fn submit_keys(
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<KeyFlow<SubmitKeys>>, Error> {
        check_access(setup, state)?;
        let built = build::key_submission(setup, state, medium(credentials)?, credentials, env)?;
        Ok(transmit(built, Origin::Fresh))
    }

    /// Builds the initialisation of a signature-id synchronisation (Formals
    /// C.8, `HKSYN` mode 2) with the reserved signature id
    /// [`SignatureId::SYNCHRONISATION`]. For a medium whose signature ids
    /// were lost or restored from an older copy.
    pub fn synchronize_signature_id(
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<KeyFlow<SyncSignatureId>>, Error> {
        check_access(setup, state)?;
        medium(credentials)?;
        let mut opening = Opening::new(setup, state, TanMethodId::ONE_STEP, state.system_id().cloned());
        opening.sealing = Sealing::ReservedId;
        let plan = Plan::new(HKIDN).segment(HksynV3 { mode: SyncMode::SignatureId });
        let built = build::signed_init(&opening, &plan, state, credentials, env)?;
        Ok(transmit(built, Origin::Fresh))
    }

    /// Builds the probe of a key change (HBCI B.6.2.1 Hinweis): "Falls der
    /// Kunde eine Schlüsseländerungsnachricht sendet, diese aber … nicht
    /// beantwortet wird, sollte das Kundenprodukt zunächst einen neuen
    /// Dialog auf Basis eines der Schlüsselpaare aufbauen. Falls diese
    /// Nachricht abgelehnt wird ist ein erneuter Versuch auf Basis eines
    /// anderen Schlüsselpaares vorzunehmen." For a medium whose current
    /// keys the bank refused while keys are staged: the initialisation of a
    /// signature-id synchronisation (Formals C.8, `HKSYN` mode 2) signed
    /// with the *staged* signing key and the reserved signature id, so that
    /// it collides with no id the new key may have signed. Accepted, the
    /// staged keys become current ([`KeysChanged::already_in_effect`]).
    ///
    /// Fails before any I/O with
    /// [`MediumError::NothingStaged`](crate::rah::MediumError::NothingStaged)
    /// if the medium has no staged signing key.
    pub fn probe_key_change(
        setup: &Setup,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<KeyFlow<ProbeKeyChange>>, Error> {
        check_access(setup, state)?;
        if medium(credentials)?.staged_key(KeyRole::Signing).is_none() {
            return Err(Error::Security(SecurityError::Medium(MediumError::NothingStaged)));
        }
        let mut opening = Opening::new(setup, state, TanMethodId::ONE_STEP, state.system_id().cloned());
        opening.sealing = Sealing::Probe;
        let plan = Plan::new(HKIDN).segment(HksynV3 { mode: SyncMode::SignatureId });
        let built = build::signed_init(&opening, &plan, state, credentials, env)?;
        Ok(transmit(built, Origin::Fresh))
    }

    /// Builds the change of the user's keys to the keys staged on the medium
    /// (HBCI B.6.2.1): `HKSAK` for each staged key, signed with the current
    /// signing key. The bank's confirmation makes the staged keys current;
    /// the bank answers already with them (B.3.1.1.3).
    ///
    /// Refused, with the dialog handed back, if nothing is staged.
    pub fn change_keys(
        self,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<KeyFlow<ChangeKeys>>, Refused<Self>> {
        let _ = state;
        let built = medium(credentials).and_then(|medium| build::key_change(&self, medium, credentials, env));
        match built {
            Ok(built) => Ok(transmit(built, Origin::Dialog(self))),
            Err(error) => Err(Refused::new(self, error)),
        }
    }

    /// Builds the lock of all the user's keys (HBCI B.6.2.4): `HKSSP`
    /// naming the signing key, signed and encrypted. After the bank's
    /// confirmation the medium signs no more, and the dialog end is
    /// encrypted but not signed.
    pub fn lock_keys(
        self,
        reason: LockReason,
        state: &AccessState,
        credentials: &Credentials,
        env: &mut Env<'_>,
    ) -> Result<Transmit<KeyFlow<LockKeys>>, Refused<Self>> {
        let _ = state;
        let built = medium(credentials).and_then(|medium| build::key_lock(&self, reason, medium, credentials, env));
        match built {
            Ok(built) => Ok(transmit(built, Origin::Dialog(self))),
            Err(error) => Err(Refused::new(self, error)),
        }
    }
}
