//! What the mock bank says about statements it delivered: the overview
//! (`HKKAU` 3) and the acknowledgement of receipt (`HKQTG` 1) [Messages
//! C.2.1.1.4.3, C.9.4].

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::electronic::ReceiptState;
use kontofux_fints::v3::segment::business::electronic::overview::{HikauV3, HikausV3, HkkauV3};
use kontofux_fints::v3::segment::business::electronic::receipt::{HiqtgsV1, HkqtgV1};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Named, head, num, refuse};
use super::super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::services::HeldStatement;
use crate::bank::transaction::Transaction;

/// `HKKAU` 3 and `HIKAU` 3 [Messages C.2.1.1.4.3]: one entry per statement
/// of the account.
pub(crate) struct StatementOverview;

impl Handler for StatementOverview {
    fn transaction(&self) -> Transaction {
        Transaction::StatementOverview
    }

    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        Ok(vec![deferred(HikausV3 { max_orders, min_signatures, security_class }, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkkau) = decode::<HkkauV3>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let named = Named::International(hkkau.account);
        let statements: Vec<HeldStatement> =
            cx.services.statements.iter().filter(|held| named.is(&held.statement.iban)).cloned().collect();
        if statements.is_empty() {
            cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
            return Ok(());
        }
        let required = cx.scenario.services.receipt_required;
        for held in &statements {
            cx.answer.data(deferred(hikau(held, required)?, Some(cx.reference)));
        }
        cx.answer.segment(cx.reference, 20, "Der Auftrag wurde ausgeführt.");
        Ok(())
    }
}

/// What the overview says about a statement: acknowledged, open (fetched
/// or not, the acknowledgement is outstanding), or not needed.
fn hikau(held: &HeldStatement, receipt_required: bool) -> Result<HikauV3, EncodeError> {
    let receipt = match (receipt_required, held.acknowledged) {
        (false, _) => ReceiptState::NotNeeded,
        (true, true) => ReceiptState::Acknowledged,
        (true, false) => ReceiptState::Open,
    };
    Ok(HikauV3 {
        number: Some(num(u64::from(held.statement.number))?),
        receipt,
        fetchable: true,
        year: Some(num(u64::from(held.statement.year))?),
        created: Some(held.statement.period.1),
        created_at: None,
        creation: None,
        document_id: None,
    })
}

/// `HKQTG` 1 [Messages C.9.4]: accepted in the message right after the
/// answer that delivered the statement, with its receipt code.
pub(crate) struct Receipt;

impl Handler for Receipt {
    fn transaction(&self) -> Transaction {
        Transaction::Receipt
    }

    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        Ok(vec![deferred(HiqtgsV1 { max_orders, min_signatures, security_class }, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkqtg) = decode::<HkqtgV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let code = hkqtg.receipt_code.map(|code| code.into_bytes());
        let Some(number) = acknowledged(cx, code.as_deref()) else {
            cx.ledger.services.refused_acknowledgements += 1;
            refuse(cx, 9210, "Quittung bezieht sich nicht auf die vorangegangene Antwort.");
            return Ok(());
        };
        if let Some(held) = cx.services.statements.iter_mut().find(|held| held.statement.number == number) {
            held.acknowledged = true;
        }
        cx.ledger.services.acknowledged.push(code);
        cx.answer.segment(cx.reference, 20, "Empfangsquittung erhalten.");
        Ok(())
    }
}

/// The statement `code` acknowledges, taken from the delivery it belongs
/// to: that of the answer right before this message, in its dialog.
fn acknowledged(cx: &mut Cx<'_>, code: Option<&[u8]>) -> Option<u32> {
    let (dialog, message) = cx.services.current.clone()?;
    let delivery = cx.services.delivered.as_mut()?;
    if delivery.dialog != dialog || delivery.message.checked_add(1) != Some(message) {
        return None;
    }
    let index = delivery.receipts.iter().position(|(_, expected)| expected.as_deref() == code)?;
    Some(delivery.receipts.remove(index).0)
}
