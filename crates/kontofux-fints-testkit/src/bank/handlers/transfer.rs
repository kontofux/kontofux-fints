//! SEPA-Einzelüberweisung, `HKCCS` [Messages C.10.2.1].
//!
//! The bank answers without a data segment: 0010 "Auftrag zur Ausführung
//! vorgemerkt", and 3070 with its processing reference as parameter, which
//! the ledger keeps as the order's id.

use kontofux_fints::types::Iban;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::transfer::{HiccssV1, HkccsV1};
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{account_number, execute, head};
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct CreditTransfer;

impl Handler for CreditTransfer {
    fn transaction(&self) -> Transaction {
        Transaction::CreditTransfer
    }

    /// `HICCSS` 1: no parameters of its own [Messages C.10.2.1].
    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hiccss = HiccssV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
        };
        Ok(vec![deferred(hiccss, Some(reference))])
    }

    /// Executes the transfer from the scenario's account the request names;
    /// 9210 for an account the bank does not hold [Messages C.10.2.1].
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkccs) = decode::<HkccsV1>(*request) else {
            cx.answer.segment(cx.reference, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(account) = debtor(cx.scenario, &hkccs.account) else {
            cx.answer.segment(cx.reference, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let order_id = execute(cx, Transaction::CreditTransfer, account, hkccs.document.into_bytes(), "TRANSFER");
        cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
        cx.answer.segment_code(
            cx.reference,
            Code::new(3070, "Auftrag wird unter Referenz verarbeitet.").parameters(vec![order_id]),
        );
        Ok(())
    }
}

/// The IBAN of the scenario's account that `kti` names, by IBAN or by
/// national account number.
pub(crate) fn debtor(scenario: &Scenario, kti: &Kti) -> Option<Iban> {
    let named = |iban: &Iban| match (&kti.iban, &kti.number) {
        (Some(named), _) => named == iban,
        (None, Some(number)) => account_number(iban) == number.as_str(),
        (None, None) => false,
    };
    scenario.accounts.iter().map(|account| &account.iban).find(|iban| named(iban)).cloned()
}
