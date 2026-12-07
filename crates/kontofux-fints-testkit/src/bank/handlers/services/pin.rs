//! The PIN at the mock bank: change (`HKPAE`), lock (`HKPSP`) and lifting
//! a lock (`HKPSA`) [PINTAN C.1.1, C.2.2, C.2.3]. Each takes effect at
//! once for the dialogs that follow; the dialog it ran in goes on.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::pintan::{HipaesV1, HipsasV1, HipspsV1, HkpaeV1};
use kontofux_fints::v3::wire::RawSegment;
use kontofux_fints::v3::wire::RawValue;

use super::super::common::{head, refuse};
use super::super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// The parameter segments of the PIN transactions have no parameters of
/// their own [PINTAN C.1.1 c), C.2.2 c), C.2.3 c)].
macro_rules! plain_parameters {
    ($segment:ident, $reference:expr) => {{
        let head = head()?;
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        Ok(vec![deferred($segment { max_orders, min_signatures, security_class }, Some($reference))])
    }};
}

/// `HKPAE` 1: the new PIN is the bank's PIN from now on.
pub(crate) struct ChangePin;

impl Handler for ChangePin {
    fn transaction(&self) -> Transaction {
        Transaction::ChangePin
    }

    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        plain_parameters!(HipaesV1, reference)
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let valid = decode::<HkpaeV1>(*request).is_ok_and(|hkpae| hkpae.pin.is_some());
        // The library hands a PIN out to nobody: the test bank reads the new
        // one from the segment itself (element 2, ISO 8859-1).
        let new_pin = match request.de(2) {
            Some(RawValue::Text(bytes)) if valid => bytes.iter().map(|&byte| char::from(byte)).collect::<String>(),
            _ => {
                refuse(cx, 9210, "Neue PIN fehlt.");
                return Ok(());
            }
        };
        cx.services.pin = new_pin;
        cx.services.pin_change_required = false;
        cx.ledger.services.pin_changes += 1;
        cx.answer.segment(cx.reference, 20, "PIN geändert.");
        Ok(())
    }
}

/// `HKPSP` 1: the PIN is locked for the dialogs that follow.
pub(crate) struct LockPin;

impl Handler for LockPin {
    fn transaction(&self) -> Transaction {
        Transaction::LockPin
    }

    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        plain_parameters!(HipspsV1, reference)
    }

    fn handle(&self, cx: &mut Cx<'_>, _request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        cx.services.pin_locked = true;
        cx.ledger.services.pin_locks += 1;
        cx.answer.segment(cx.reference, 20, "PIN gesperrt.");
        Ok(())
    }
}

/// `HKPSA` 1: the lock is lifted.
pub(crate) struct UnlockPin;

impl Handler for UnlockPin {
    fn transaction(&self) -> Transaction {
        Transaction::UnlockPin
    }

    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        plain_parameters!(HipsasV1, reference)
    }

    fn handle(&self, cx: &mut Cx<'_>, _request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        cx.services.pin_locked = false;
        cx.ledger.services.pin_unlocks += 1;
        cx.answer.segment(cx.reference, 20, "PIN-Sperre aufgehoben.");
        Ok(())
    }
}
