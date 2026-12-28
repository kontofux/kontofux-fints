//! Terminierte SEPA-Überweisung [Messages C.10.2.2]: the bank accepts a
//! transfer for its date and answers with its order id (`HKCSE`, `HICSE`),
//! lists the pending ones (`HKCSB`, `HICSB`), changes (`HKCSA`, `HICSA`)
//! and deletes (`HKCSL`) one by its order id.
//!
//! The pending transfers are what the ledger says: every executed `HKCSE`,
//! with the document of its last change, unless it was deleted.

use kontofux_fints::types::{Iban, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::scheduled::{
    DeleteScheduledParameters, HicsaV1, HicsasV1, HicsbV1, HicsbV2, HicsbsV1, HicsbsV2, HicseV1, HicsesV1, HicslsV1,
    HkcsaV1, HkcsbV1, HkcsbV2, HkcseV1, HkcslV1, ScheduledListParametersV1, ScheduledListParametersV2,
    ScheduledTransferParameters,
};
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, binary, entries_page, execute, head, kti, list_page, num, record, refuse, text};
use super::transfer::debtor;
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct ScheduledTransfer;

impl Handler for ScheduledTransfer {
    fn transaction(&self) -> Transaction {
        Transaction::ScheduledTransfer
    }

    /// `HICSES` 1: a lead time of 1 to 90 days.
    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hicses = HicsesV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: ScheduledTransferParameters { min_lead_days: num(1)?, max_lead_days: num(90)? },
        };
        Ok(vec![deferred(hicses, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcse) = decode::<HkcseV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(account) = debtor(cx.scenario, &hkcse.account) else {
            refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let transaction = Transaction::ScheduledTransfer;
        let order_id = execute(cx, transaction, account, hkcse.document.into_bytes(), "SCHEDULED");
        cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
        cx.answer.data(deferred(HicseV1 { order_id: Some(text(&order_id)?) }, Some(cx.reference)));
        Ok(())
    }
}

/// A pending scheduled transfer as the ledger leaves it.
#[derive(Clone)]
struct Pending {
    order_id: String,
    account: Iban,
    document: Vec<u8>,
}

/// The pending scheduled transfers, in the order they were submitted.
fn pending(cx: &Cx<'_>) -> Vec<Pending> {
    let mut pending: Vec<Pending> = Vec::new();
    for order in &cx.ledger.executed {
        let id = order.order_id();
        match order.transaction() {
            Transaction::ScheduledTransfer => pending.push(Pending {
                order_id: id.to_owned(),
                account: order.account().clone(),
                document: order.document().to_vec(),
            }),
            Transaction::ModifyScheduledTransfer => {
                if let Some(changed) = pending.iter_mut().find(|pending| pending.order_id == id) {
                    changed.document = order.document().to_vec();
                }
            }
            Transaction::DeleteScheduledTransfer => pending.retain(|pending| pending.order_id != id),
            _ => {}
        }
    }
    pending
}

pub(crate) struct ScheduledTransfers;

impl Handler for ScheduledTransfers {
    fn transaction(&self) -> Transaction {
        Transaction::ScheduledTransfers
    }

    /// `HICSBS` 1 or 2 ([`Scenario::segment_versions`]): no period, no
    /// limit; version 2 names the scenario's pain.001 schemas.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::ScheduledTransfers, &[1, 2]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                2 => {
                    let formats = scenario.sepa_descriptors.iter().filter(|d| d.as_str().contains("pain.001"));
                    let parameters = ScheduledListParametersV2 {
                        max_entries_allowed: false,
                        period_allowed: false,
                        formats: formats.cloned().collect(),
                    };
                    deferred(HicsbsV2 { max_orders, min_signatures, security_class, parameters }, at)
                }
                _ => {
                    let parameters = ScheduledListParametersV1 { max_entries_allowed: false, period_allowed: false };
                    deferred(HicsbsV1 { max_orders, min_signatures, security_class, parameters }, at)
                }
            })
            .collect())
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        list_request(request).map_or(1, |(_, touchdown)| list_page(touchdown.as_ref()))
    }

    /// One `HICSB` per pending transfer of the account, in the version of
    /// the request, cut as [`Scenario::entries_per_page`] says; 3010 if
    /// there is none.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let asked = list_request(request)
            .and_then(|(account, touchdown)| debtor(cx.scenario, &account).map(|account| (account, touchdown)));
        let Some((account, touchdown)) = asked else {
            refuse(cx, 9210, "Keine gültige IBAN des Kunden.");
            return Ok(());
        };
        let listed: Vec<Pending> = pending(cx).into_iter().filter(|pending| pending.account == account).collect();
        let descriptor = listed_schema(cx.scenario);
        for pending in entries_page(cx, Transaction::ScheduledTransfers, &listed, touchdown.as_ref()) {
            let (account, document, order_id) =
                (kti(cx.scenario, &pending.account)?, binary(&pending.document)?, Some(text(&pending.order_id)?));
            let descriptor = descriptor.clone();
            cx.answer.data(match request.head().version {
                2 => {
                    let segment = HicsbV2 {
                        account,
                        descriptor,
                        document,
                        order_id,
                        cancellation: None,
                        changeable: Some(true),
                        status: None,
                    };
                    deferred(segment, Some(cx.reference))
                }
                _ => {
                    let segment = HicsbV1 {
                        account,
                        descriptor,
                        document,
                        order_id,
                        deletable: Some(true),
                        changeable: Some(true),
                    };
                    deferred(segment, Some(cx.reference))
                }
            });
        }
        Ok(())
    }
}

/// The account and touchdown point of `HKCSB` 1 or 2 (same elements).
fn list_request(request: &RawSegment<'_, '_>) -> Option<(Kti, Option<Touchdown>)> {
    match request.head().version {
        2 => decode::<HkcsbV2>(*request).ok().map(|hkcsb| (hkcsb.account, hkcsb.touchdown)),
        _ => decode::<HkcsbV1>(*request).ok().map(|hkcsb| (hkcsb.account, hkcsb.touchdown)),
    }
}

/// The pain.001 schema the bank lists its transfers in: the scenario's
/// first.
fn listed_schema(scenario: &Scenario) -> kontofux_fints::types::SepaDescriptor {
    scenario
        .sepa_descriptors
        .iter()
        .find(|descriptor| descriptor.as_str().contains("pain.001"))
        .cloned()
        .unwrap_or_else(crate::fixtures::pain_001)
}

pub(crate) struct ModifyScheduledTransfer;

impl Handler for ModifyScheduledTransfer {
    fn transaction(&self) -> Transaction {
        Transaction::ModifyScheduledTransfer
    }

    /// `HICSAS` 1: a lead time of 1 to 90 days.
    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = ScheduledTransferParameters { min_lead_days: num(1)?, max_lead_days: num(90)? };
        Ok(vec![deferred(HicsasV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    /// Replaces the document of the pending transfer with the order id;
    /// one the bank does not hold is declined. `HICSA` keeps the id.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcsa) = decode::<HkcsaV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let id = hkcsa.order_id.as_str().to_owned();
        let Some(listed) = pending(cx).into_iter().find(|pending| pending.order_id == id) else {
            refuse(cx, 9210, "Auftrag existiert nicht, Auftragsidentifikation unbekannt.");
            return Ok(());
        };
        record(cx, Transaction::ModifyScheduledTransfer, listed.account, hkcsa.document.into_bytes(), &id);
        cx.answer.segment(cx.reference, 10, "Auftrag entgegengenommen.");
        cx.answer.data(deferred(HicsaV1 { order_id: text(&id)?, previous_order_id: None }, Some(cx.reference)));
        Ok(())
    }
}

pub(crate) struct DeleteScheduledTransfer;

impl Handler for DeleteScheduledTransfer {
    fn transaction(&self) -> Transaction {
        Transaction::DeleteScheduledTransfer
    }

    /// `HICSLS` 1: whether the order data must be sent, as the scenario
    /// says ([`Scenario::order_data_required`]).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = DeleteScheduledParameters { order_data_required: scenario.order_data_required };
        Ok(vec![deferred(HicslsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    /// Deletes the pending transfer with the order id; no data segment
    /// [Messages C.10.2.2.4].
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcsl) = decode::<HkcslV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if cx.scenario.order_data_required && hkcsl.document.is_none() {
            refuse(cx, 9010, "Auftrag abgelehnt - Auftragsdaten fehlen.");
            return Ok(());
        }
        let id = hkcsl.order_id.as_str().to_owned();
        let Some(listed) = pending(cx).into_iter().find(|pending| pending.order_id == id) else {
            refuse(cx, 9210, "Auftrag existiert nicht bzw. wurde bereits ausgeführt.");
            return Ok(());
        };
        record(cx, Transaction::DeleteScheduledTransfer, listed.account, Vec::new(), &id);
        cx.answer.segment(cx.reference, 20, "Auftrag gelöscht.");
        Ok(())
    }
}
