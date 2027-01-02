//! Managing the online-banking PIN [PINTAN C.1, C.2]: change it
//! (`HKPAE`), lock it (`HKPSP`), and lift a lock (`HKPSA`).
//!
//! # A PIN change and the credentials
//!
//! The library never keeps a PIN (docs/ARCHITECTURE.md §15.1), so it does
//! not swap the application's credentials either. The application keeps
//! the new [`Pin`], lends it to [`ChangePin::new`] (which copies it for the
//! request and erases the copy when the operation is dropped) and replaces
//! its [`Credentials`](crate::security::Credentials) with
//! `Credentials::pin(new_pin)` once the bank confirmed the change:
//!
//! - every message up to the bank's confirmation is signed with the old
//!   PIN, the TAN that authorises the change included [PINTAN C.1.1: "Zur
//!   Änderung der PIN ist im Signaturabschluss die alte PIN"];
//! - the dialog is ended right after the confirmation [PINTAN B.4.3.1.1],
//!   signed with the new PIN, which is the valid one from then on (the
//!   standard does not say which PIN signs that `HKEND`; this is the
//!   library's reading, a bank that differs is a `Quirk`);
//! - a change whose outcome is unknown is an order in doubt
//!   ([`Error::InDoubt`](crate::Error::InDoubt), when the answer was lost or
//!   the bank's codes leave it open, which 9800 "Dialog abgebrochen" alone
//!   does): the bank may or may not have the new PIN.
//!   Keep both and let the next login tell: try the new PIN first, once, and
//!   only if the bank refuses it the old one, once; each refused attempt
//!   counts towards the lock. The drivers send nothing
//!   more with the old PIN then: they neither end the dialog, which the bank
//!   times out, nor give the answer to the challenge again in a new dialog.
//!   The same goes for a lock in doubt, and for a confirmed one.
//!
//! A PIN change needs strong customer authentication [PINTAN C.1.1,
//! "Hinweis"]. A bank that forces one (return code 3916 at the login) or a
//! first access is handled in a dialog of its own
//! (`Dialog::open_for` of the engine) [PINTAN
//! B.4.3.1.1, B.4.3.1.2].
//!
//! # The new credentials after a challenge
//!
//! The challenge of a PIN change holds no PIN, neither in memory nor in its
//! bytes (docs/ARCHITECTURE.md §15.1): resumed in this process or after a
//! restart, the change ends with the bank's confirmation, and the
//! application swaps its credentials as above. Where the driver ends the
//! dialog itself (`Access::manage` without a challenge), it signs that end
//! with the new PIN, which the operation still holds then. The convenience
//! crate's `change_pin` keeps the new PIN while the change waits for its TAN
//! and hands back the new credentials.

use std::fmt;

use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::Error;
use crate::sealed;
use crate::security::Credentials;
use crate::types::Pin;
use crate::v3::segment::pintan::{HipinsV1, HkpaeV1, HkpsaV1, HkpspV1};
use crate::v3::segment::{EncodeError, Segment};

/// The new PIN within the bank's limits: "Minimale PIN-Länge" and
/// "Maximale PIN-Länge" of `HIPINS` [PINTAN B.8.1], counted in characters.
/// The character set is checked when the segment is written (a character
/// outside it is [`EncodeError::UnrepresentableSecret`]).
fn check_limits(pin: &Pin, cx: &PlanCx<'_>) -> Result<(), Error> {
    let length = pin.expose().chars().count();
    let parameters = cx.parameters::<HipinsV1>().map(|hipins| hipins.parameters);
    let (min, max) = parameters.map_or((None, None), |parameters| (parameters.min_pin_len, parameters.max_pin_len));
    let as_len = |limit: crate::v3::segment::element::Num<2>| usize::try_from(limit.get()).unwrap_or(usize::MAX);
    if min.map(as_len).is_some_and(|min| length < min) || length == 0 {
        return Err(Error::Invalid(EncodeError::Invalid { field: "pin" }));
    }
    match max.map(as_len) {
        Some(max) if length > max => Err(Error::Invalid(EncodeError::TooLong { field: "pin", max })),
        _ => Ok(()),
    }
}

/// Changes the user's PIN (`HKPAE`) [PINTAN C.1.1].
///
/// An order: its request is recorded as an intent before it is sent, so
/// that a lost answer leaves a trace. Refused before sending when the new
/// PIN does not fit the bank's limits ("Minimale/Maximale PIN-Länge" in
/// `HIPINS`, the character set) or the bank does not offer the change.
pub struct ChangePin {
    new_pin: Pin,
}

impl ChangePin {
    /// A change to `new_pin`. The operation keeps a copy of it, erased when
    /// the operation is dropped; the application keeps `new_pin` for its
    /// credentials after the change.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// use kontofux_fints::op::ChangePin;
    ///
    /// let new_pin = fixtures::new_pin();
    /// let step = access.manage(&credentials, ChangePin::new(&new_pin))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(new_pin: &Pin) -> Self {
        Self { new_pin: Pin::new(new_pin.expose().to_owned()) }
    }
}

impl fmt::Debug for ChangePin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let _ = &self.new_pin;
        f.write_str("ChangePin(***)")
    }
}

impl sealed::Sealed for ChangePin {}

impl Operation for ChangePin {
    type Output = ();
    const KIND: OperationKind = OperationKind::ChangePin;

    /// `HKPAE` with the new PIN, as an order [PINTAN C.1.1 a)]; the old
    /// PIN signs the message. `HKTAN` goes with it where `HIPINS` asks for
    /// it, as for every transaction.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.offered::<HkpaeV1>()?;
        check_limits(&self.new_pin, cx)?;
        let hkpae = HkpaeV1 { pin: Some(Pin::new(self.new_pin.expose().to_owned())) };
        Ok(Plan::new(HkpaeV1::ID).segment(hkpae))
    }

    /// "Es werden keine Datensegmente zurückgemeldet" [PINTAN C.1.1 b)]:
    /// the bank's codes are the result.
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }

    fn credentials_after(&self) -> Option<Credentials> {
        Some(Credentials::pin(Pin::new(self.new_pin.expose().to_owned())))
    }
}

/// Locks the user's online access (`HKPSP`) [PINTAN C.2.2], for example
/// when the PIN may be known to someone else. The message must carry a
/// valid PIN "selbst wenn diese kompromittiert sein sollte"; how much is
/// locked is the bank's decision, given in its return codes. An order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockPin(());

impl LockPin {
    /// Locks the access.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// use kontofux_fints::op::LockPin;
    ///
    /// let step = access.manage(&credentials, LockPin::new())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new() -> Self {
        Self(())
    }
}

impl Default for LockPin {
    fn default() -> Self {
        Self::new()
    }
}

impl sealed::Sealed for LockPin {}

impl Operation for LockPin {
    type Output = ();
    const KIND: OperationKind = OperationKind::LockPin;

    /// `HKPSP`, the segment head only, as an order [PINTAN C.2.2 a)].
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.offered::<HkpspV1>()?;
        Ok(Plan::new(HkpspV1::ID).segment(HkpspV1 {}))
    }

    /// No data segments [PINTAN C.2.2 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}

/// Lifts a lock of the PIN (`HKPSA`) [PINTAN C.2.3] with the right PIN and
/// a TAN, where the bank allows a dialog with the locked PIN in which
/// nothing but this is sent: run it in a dialog of its own
/// (`Dialog::open_for` of the engine). Banks usually
/// allow a single attempt. An order. While it is in doubt, and when its
/// challenge is cancelled, the drivers do not end the dialog: the PIN that
/// would sign the end may still be locked, and the bank times the dialog out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockPin(());

impl UnlockPin {
    /// Lifts the lock.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// use kontofux_fints::op::UnlockPin;
    ///
    /// let step = access.manage(&credentials, UnlockPin::new())?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new() -> Self {
        Self(())
    }
}

impl Default for UnlockPin {
    fn default() -> Self {
        Self::new()
    }
}

impl sealed::Sealed for UnlockPin {}

impl Operation for UnlockPin {
    type Output = ();
    const KIND: OperationKind = OperationKind::UnlockPin;

    /// `HKPSA`, the segment head only, as an order [PINTAN C.2.3 a)]: PIN
    /// and TAN are in the signature tail.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.offered::<HkpsaV1>()?;
        Ok(Plan::new(HkpsaV1::ID).segment(HkpsaV1 {}))
    }

    /// No data segments [PINTAN C.2.3 b)].
    fn output(_answer: &mut AnswerCx<'_, '_>) -> Result<(), Error> {
        Ok(())
    }
}
