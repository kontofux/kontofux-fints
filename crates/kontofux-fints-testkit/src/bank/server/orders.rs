//! Business transactions in an open dialog at the mock bank: refusals of
//! the scenario, strong customer authentication, and execution by the
//! transaction's handler.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::Segment;
use kontofux_fints::v3::segment::pintan::HktanV7;
use kontofux_fints::v3::wire::{RawSegment, SegmentBuf};

use super::reply::Answer;
use super::request::{Request, with_segment};
use super::{Marks, Work, sca, transaction_of, vop};
use crate::bank::Bank;
use crate::bank::handlers::{self, Cx};
use crate::bank::transaction::{Sca, Transaction};
use kontofux_fints::types::SegmentId;

/// Executes the order segments of a message in an open dialog, with the
/// Verification of Payee that goes with them ([`vop`]). A message with
/// `HKVPP` and no order asks again for a pending result.
pub(crate) fn execute(bank: &mut Bank, request: &Request<'_>) -> Result<Answer, EncodeError> {
    let mut answer = Answer::default();
    let orders: Vec<_> = request.orders().filter(|segment| !auxiliary(segment.head().id)).collect();
    let payee = vop::sent(request, orders.is_empty());
    if orders.is_empty() {
        if let Some(sent) = &payee {
            vop::poll(bank, request, sent, &mut answer)?;
        }
        return Ok(answer);
    }
    for segment in orders {
        let number = segment.head().number;
        let Some(transaction) =
            transaction_of(segment.head().id).filter(|transaction| bank.scenario.offered.contains(transaction))
        else {
            answer.message(9050, "Die Nachricht enthält Fehler.");
            answer.segment(number, 9010, "Geschäftsvorfall nicht unterstützt.");
            continue;
        };
        *bank.ledger.submissions.entry(transaction).or_insert(0) += 1;
        if let Some(text) = restricted(bank, request, transaction) {
            answer.message(9050, "Die Nachricht enthält Fehler.");
            answer.segment(number, 9010, text);
            continue;
        }
        if let Some(refusal) = bank.scenario.refusal_of(transaction).cloned() {
            answer.message(9050, "Die Nachricht enthält Fehler.");
            answer.segment(number, refusal.code.get(), &refusal.text);
            continue;
        }
        if demands_hktan(bank, request, transaction) {
            answer.message(9050, "Die Nachricht enthält Fehler.");
            answer.segment(number, 9075, "Starke Kundenauthentifizierung notwendig.");
            continue;
        }
        let marks = match &payee {
            Some(sent) => match vop::gate(bank, request, sent, transaction, &segment, &mut answer)? {
                Some(marks) => marks,
                None => continue,
            },
            None => Marks::default(),
        };
        let owned = segment.to_owned_segment();
        let sca = if marks.exempt { Sca::Exempt } else { sca_for(bank, request, transaction, &segment) };
        let work = Work::Order { transaction, segment: owned.clone(), marks: marks.clone() };
        match sca::order(bank, request, &mut answer, sca, work)? {
            Some(pending) => {
                if let Some(dialog) = bank.server.dialogs.get_mut(&request.dialog) {
                    dialog.pending = Some(pending);
                }
            }
            None => run(bank, transaction, &owned, &mut answer, number, &marks)?,
        }
    }
    Ok(answer)
}

/// Why the dialog of `request` does not admit `transaction`, if it does
/// not: a dialog of its own admits nothing but the transaction its
/// initialisation named [PINTAN B.4.3.1]; while the PIN must be changed,
/// an ordinary dialog admits nothing [PINTAN B.4.3.1.2].
fn restricted(bank: &Bank, request: &Request<'_>, transaction: Transaction) -> Option<&'static str> {
    let isolated = bank.server.dialogs.get(&request.dialog).and_then(|dialog| dialog.isolated);
    match isolated {
        Some(named) if named != transaction.segment() => {
            Some("Im Dialog ist nur der eingereichte Geschäftsvorfall zulässig.")
        }
        Some(_) => None,
        None if bank.services.pin_change_required => Some("PIN muss zuerst geändert werden."),
        None => None,
    }
}

/// Whether the bank refuses `transaction` for want of `HKTAN` although its
/// `HIPINS` exempts it ([`Scenario::hipins_without_tan`](crate::bank::Scenario::hipins_without_tan)).
fn demands_hktan(bank: &Bank, request: &Request<'_>, transaction: Transaction) -> bool {
    let two_step = request.signature.as_ref().is_some_and(|signature| signature.method.is_two_step());
    two_step
        && sca::hktan(request).is_none()
        && bank.scenario.hipins_exempt.contains(&transaction)
        && bank.scenario.sca_of(transaction) != Sca::NotRequired
}

/// The segments of a message that go with its orders: `HKTAN` and those of
/// the Verification of Payee.
fn auxiliary(id: SegmentId) -> bool {
    id == HktanV7::ID || vop::is_vop(id)
}

/// What the scenario demands for `transaction` in this message, on the
/// page its segment asks for: strong authentication only where the message
/// can give it (a two-step dialog with `HKTAN`).
fn sca_for(bank: &Bank, request: &Request<'_>, transaction: Transaction, segment: &RawSegment<'_, '_>) -> Sca {
    let two_step = request.signature.as_ref().is_some_and(|signature| signature.method.is_two_step());
    if !two_step || sca::hktan(request).is_none() {
        return Sca::NotRequired;
    }
    let page = handlers::of(transaction).map_or(1, |handler| handler.page(segment));
    bank.scenario.sca_of_page(transaction, page)
}

/// Executes one transaction with its handler; the answer refers to
/// `reference`. Adds the scenario's warnings.
pub(crate) fn run(
    bank: &mut Bank,
    transaction: Transaction,
    segment: &SegmentBuf,
    answer: &mut Answer,
    reference: u16,
    marks: &Marks,
) -> Result<(), EncodeError> {
    let Some(handler) = handlers::of(transaction) else {
        answer.message(9050, "Die Nachricht enthält Fehler.");
        answer.segment(reference, 9010, "Geschäftsvorfall nicht unterstützt.");
        return Ok(());
    };
    let mut cx = Cx {
        scenario: &bank.scenario,
        ledger: &mut bank.ledger,
        answer: &mut *answer,
        reference,
        standing_orders: &mut bank.standing_orders,
        trusted: &mut bank.trusted,
        exemptions: &mut bank.exemptions,
        debits: &mut bank.debits,
        securities: &mut bank.securities,
        services: &mut bank.services,
        marks,
    };
    with_segment(segment, |raw| handler.handle(&mut cx, raw)).ok_or(EncodeError::Invalid { field: "segment" })??;
    for warning in &bank.scenario.warnings {
        answer.segment(reference, warning.code.get(), &warning.text);
    }
    Ok(())
}
