//! The payer's side of direct debits: listing those that can be returned
//! (`HKDSB`) [Messages C.10.2.5.3] and returning one (`HKDSW`) [Messages
//! C.10.2.5.2]. A returned debit stays in the list, marked as returned.

use kontofux_fints::types::Bic;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::debit::returned::{
    HidsbV1, HidsbsV1, HidswsV1, HkdsbV1, HkdswV1, ReturnDebitParameters, ReturnableDebitsParameters,
};
use kontofux_fints::v3::segment::group::{Kti, Tsp};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Head, Named, TEST_BIC, btg, entries_page, head, kti, list_page, num, record, refuse, text};
use super::super::{Cx, Handler};
use crate::bank::returned::MockReturnableDebit;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// The id under which the ledger records the return of the scenario's
/// debit at `index`: the bank's id, or one of its place in the list.
fn ledger_id(index: usize, debit: &MockReturnableDebit) -> String {
    debit.order_id.clone().unwrap_or_else(|| format!("RETURNED-{index}"))
}

/// Whether the debit at `index` was returned, before the scenario or in it.
fn is_returned(cx: &Cx<'_>, index: usize, debit: &MockReturnableDebit) -> bool {
    let id = ledger_id(index, debit);
    let mut returns = cx.ledger.executed.iter().filter(|o| o.transaction() == Transaction::ReturnDirectDebit);
    debit.returned.is_some() || returns.any(|order| order.order_id() == id)
}

/// `HKDSB`.
pub(crate) struct ReturnableDebits;

impl Handler for ReturnableDebits {
    fn transaction(&self) -> Transaction {
        Transaction::ReturnableDebits
    }

    /// `HIDSBS` 1: no limit, a period where the scenario allows it, 56 days
    /// kept.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = ReturnableDebitsParameters {
            max_entries_allowed: false,
            period_allowed: scenario.returns.period_allowed,
            retention_days: num(56)?,
        };
        Ok(vec![deferred(HidsbsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkdsbV1>(*request).map_or(1, |hkdsb| list_page(hkdsb.touchdown.as_ref()))
    }

    /// One `HIDSB` per debit of the account booked in the period asked for.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkdsb) = decode::<HkdsbV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let scenario = cx.scenario;
        if !scenario.returns.period_allowed && (hkdsb.from.is_some() || hkdsb.until.is_some()) {
            refuse(cx, 9010, "Zeitraum nicht erlaubt.");
            return Ok(());
        }
        let account = Named::International(hkdsb.account);
        let kept: Vec<(usize, &MockReturnableDebit)> = scenario
            .returns
            .debits
            .iter()
            .enumerate()
            .filter(|(_, debit)| account.is(&debit.account))
            .filter(|(_, debit)| hkdsb.from.is_none_or(|from| debit.booked >= from))
            .filter(|(_, debit)| hkdsb.until.is_none_or(|until| debit.booked <= until))
            .collect();
        for (index, debit) in entries_page(cx, Transaction::ReturnableDebits, &kept, hkdsb.touchdown.as_ref()) {
            let revoked = is_returned(cx, index, debit);
            cx.answer.data(deferred(listed(scenario, debit, revoked)?, Some(cx.reference)));
        }
        Ok(())
    }
}

/// A debit as `HIDSB` describes it.
fn listed(scenario: &Scenario, debit: &MockReturnableDebit, revoked: bool) -> Result<HidsbV1, EncodeError> {
    let bic = Bic::parse(TEST_BIC).map_err(|_| EncodeError::Invalid { field: "bic" })?;
    Ok(HidsbV1 {
        account: kti(scenario, &debit.account)?,
        booked: Tsp { date: debit.booked, time: None },
        amount: btg(&debit.amount)?,
        creditor_account: Some(Kti {
            iban: Some(debit.creditor_iban.clone()),
            bic: Some(bic),
            number: None,
            subaccount: None,
            bank: None,
        }),
        creditor_name: Some(text(&debit.creditor_name)?),
        transaction_code: Some(text("NDDT+105")?),
        end_to_end_id: debit.end_to_end_id.as_deref().map(text).transpose()?,
        mandate_id: debit.mandate_id.as_deref().map(text).transpose()?,
        creditor_id: debit.creditor_id.as_deref().map(text).transpose()?,
        purpose: debit.purpose.as_deref().map(text).transpose()?,
        order_id: debit.order_id.as_deref().map(text).transpose()?,
        value_date: Some(debit.booked),
        revoked,
        revoked_on: debit.returned,
    })
}

/// `HKDSW`.
pub(crate) struct Return;

impl Handler for Return {
    fn transaction(&self) -> Transaction {
        Transaction::ReturnDirectDebit
    }

    /// `HIDSWS` 1: whether the data are needed and the price, as the
    /// scenario says.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = ReturnDebitParameters {
            order_data_required: scenario.returns.needs_order_data,
            price: scenario.returns.price.as_ref().map(btg).transpose()?,
        };
        Ok(vec![deferred(HidswsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    /// Returns the debit the request names by its id, or by its data where
    /// the bank needs them, with the refusals of the standard: unknown,
    /// ambiguous, returned already, too late.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkdsw) = decode::<HkdswV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let scenario = cx.scenario;
        let data_complete = hkdsw.account.is_some()
            && hkdsw.booked.is_some()
            && hkdsw.amount.is_some()
            && hkdsw.creditor_account.is_some()
            && hkdsw.creditor_name.is_some();
        let complete = if scenario.returns.needs_order_data { data_complete } else { hkdsw.order_id.is_some() };
        if !complete {
            refuse(cx, 9160, "Angaben zur Lastschrift fehlen.");
            return Ok(());
        }
        let named: Vec<(usize, &MockReturnableDebit)> =
            scenario.returns.debits.iter().enumerate().filter(|(_, debit)| fits(&hkdsw, debit)).collect();
        let refusal = match named.as_slice() {
            [] => "Angegebene SEPA-Lastschrift existiert nicht.",
            [(index, debit)] if is_returned(cx, *index, debit) => "SEPA-Lastschrift ist nicht rückgabefähig.",
            [(_, debit)] if debit.expired => "Rückgabefrist überschritten.",
            [(index, debit)] => {
                let (id, account) = (ledger_id(*index, debit), debit.account.clone());
                record(cx, Transaction::ReturnDirectDebit, account, Vec::new(), &id);
                cx.answer.segment(cx.reference, 10, "Auftrag entgegengenommen.");
                return Ok(());
            }
            _ => "SEPA-Lastschrift ist nicht eindeutig identifizierbar.",
        };
        refuse(cx, 9010, refusal);
        Ok(())
    }
}

/// Whether everything `hkdsw` says fits `debit`.
fn fits(hkdsw: &HkdswV1, debit: &MockReturnableDebit) -> bool {
    let is = |account: &Option<Kti>, iban| account.clone().is_none_or(|account| Named::International(account).is(iban));
    let id = hkdsw.order_id.as_ref().is_none_or(|id| debit.order_id.as_deref() == Some(id.as_str()));
    let end_to_end = hkdsw.end_to_end_id.as_ref().is_none_or(|id| debit.end_to_end_id.as_deref() == Some(id.as_str()));
    is(&hkdsw.account, &debit.account)
        && is(&hkdsw.creditor_account, &debit.creditor_iban)
        && id
        && end_to_end
        && hkdsw.amount.is_none_or(|amount| amount.value == debit.amount.value)
        && hkdsw.booked.is_none_or(|booked| booked.date == debit.booked)
}
