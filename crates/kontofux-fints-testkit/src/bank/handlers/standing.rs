//! SEPA-Daueraufträge [Messages C.10.2.3]: create (`HKCDE`), list
//! (`HKCDB`, cut into pages of the scenario's size with touchdown points),
//! modify (`HKCDN`) and delete (`HKCDL`) the bank's standing orders.
//!
//! The bank allows every rhythm and day; dated changes and deletions as
//! the scenario says. Orders are found by their order id; one the bank
//! lists as not changeable or not deletable is declined with 9010.

use kontofux_fints::op::{ScheduleUnit, StandingOrderSchedule};
use kontofux_fints::payload::SepaDocument;
use kontofux_fints::types::Touchdown;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::standing::{
    CreateParameters, DeleteParameters, DeleteParametersV2, HicdbV1, HicdbV2, HicdbsV1, HicdbsV2, HicdeV1, HicdesV1,
    HicdlsV1, HicdlsV2, HicdnV1, HicdnsV1, HkcdbV1, HkcdbV2, HkcdeV1, HkcdlV1, HkcdlV2, HkcdnV1, ListParameters,
    ListParametersV2, ModifyParameters, MonthDays, MonthlyRhythms, Weekdays, WeeklyRhythms,
};
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, Named, amend, binary, execute, head, kti, num, refuse, text};
use super::transfer::debtor;
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::standing::MockStandingOrder;
use crate::bank::transaction::Transaction;

mod convert;
mod suspend;

pub(crate) use self::suspend::Suspend;

use self::convert::{details, schedule, suspension};

const TOUCHDOWN_PREFIX: &str = "TESTKIT-CDB-";

pub(crate) struct Create;

impl Handler for Create {
    fn transaction(&self) -> Transaction {
        Transaction::CreateStandingOrder
    }

    /// `HICDES` 1: every rhythm, every day or those of the scenario,
    /// monthly and weekly.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hicdes = HicdesV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: CreateParameters {
                max_purpose_lines: num(4)?,
                min_lead_days: num(1)?,
                max_lead_days: num(360)?,
                monthly_rhythms: MonthlyRhythms::all(),
                month_days: month_days(scenario)?,
                weekly_rhythms: Some(WeeklyRhythms::all()),
                weekdays: Some(Weekdays::all()),
            },
        };
        Ok(vec![deferred(hicdes, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcde) = decode::<HkcdeV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let (Some(account), Some(plan)) = (debtor(cx.scenario, &hkcde.account), schedule(&hkcde.details)) else {
            refuse(cx, 9210, "Auftrag kann so nicht ausgeführt werden.");
            return Ok(());
        };
        if !day_allowed(cx.scenario, &plan) {
            refuse(cx, 9210, "Ausführungstag nicht zulässig.");
            return Ok(());
        }
        let document = hkcde.document.into_bytes();
        let order_id = execute(cx, Transaction::CreateStandingOrder, account.clone(), document.clone(), "STO");
        let created = SepaDocument::new(hkcde.descriptor, document);
        cx.standing_orders.push(MockStandingOrder::new(account, &order_id, created, plan));
        cx.answer.segment(cx.reference, 20, "Dauerauftrag eingerichtet.");
        cx.answer.data(deferred(HicdeV1 { order_id: Some(text(&order_id)?) }, Some(cx.reference)));
        Ok(())
    }
}

pub(crate) struct List;

impl Handler for List {
    fn transaction(&self) -> Transaction {
        Transaction::StandingOrders
    }

    /// `HICDBS` 1 or 2 ([`Scenario::segment_versions`]): the client may not
    /// limit the number of entries; version 2 names the scenario's pain.001
    /// schemas [CR0540 A.1.1.1.4].
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::StandingOrders, &[1, 2]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                2 => {
                    let formats = scenario.sepa_descriptors.iter().filter(|d| d.as_str().contains("pain.001"));
                    let parameters = ListParametersV2 {
                        max_entries_allowed: false,
                        purpose_codes: None,
                        formats: formats.cloned().collect(),
                    };
                    deferred(HicdbsV2 { max_orders, min_signatures, security_class, parameters }, at)
                }
                _ => {
                    let parameters = ListParameters { max_entries_allowed: false };
                    deferred(HicdbsV1 { max_orders, min_signatures, security_class, parameters }, at)
                }
            })
            .collect())
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        list_request(request).map_or(1, |(_, touchdown)| first(touchdown.as_ref()).map_or(0, |first| first + 1))
    }

    /// One `HICDB` per order of the account, at most the scenario's number
    /// per answer; 3040 with the touchdown point of the next page, 3010 for
    /// an account without orders [Messages C.10.2.3.4, Formals B.6.3].
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Some((account, touchdown)) = list_request(request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let named = Named::International(account);
        let orders: Vec<MockStandingOrder> =
            cx.standing_orders.iter().filter(|order| named.is(&order.account)).cloned().collect();
        let Some(start) = first(touchdown.as_ref()).and_then(|first| usize::try_from(first).ok()) else {
            refuse(cx, 9210, "Aufsetzpunkt ungültig.");
            return Ok(());
        };
        if orders.is_empty() {
            cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
            return Ok(());
        }
        let size = cx.scenario.standing_orders_per_page.unwrap_or(orders.len()).max(1);
        let end = start.saturating_add(size).min(orders.len());
        for order in orders.get(start..end).unwrap_or_default() {
            let hicdb = listed(cx.scenario, order)?;
            cx.answer.data(match request.head().version {
                2 => deferred(listed_v2(hicdb), Some(cx.reference)),
                _ => deferred(hicdb, Some(cx.reference)),
            });
        }
        if end < orders.len() {
            let more = Code::new(3040, "Es liegen weitere Informationen vor.");
            cx.answer.segment_code(cx.reference, more.parameters([format!("{TOUCHDOWN_PREFIX}{end}")]));
        } else {
            cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        }
        Ok(())
    }
}

/// The account and touchdown point of `HKCDB` 1 or 2 (same elements).
fn list_request(request: &RawSegment<'_, '_>) -> Option<(Kti, Option<Touchdown>)> {
    match request.head().version {
        2 => decode::<HkcdbV2>(*request).ok().map(|hkcdb| (hkcdb.account, hkcdb.touchdown)),
        _ => decode::<HkcdbV1>(*request).ok().map(|hkcdb| (hkcdb.account, hkcdb.touchdown)),
    }
}

/// An order as `HICDB` 2 lists it: details in group version 4, no time.
fn listed_v2(hicdb: HicdbV1) -> HicdbV2 {
    HicdbV2 {
        account: hicdb.account,
        descriptor: hicdb.descriptor,
        document: hicdb.document,
        order_id: hicdb.order_id,
        details: hicdb.details.into(),
        suspension: hicdb.suspension,
        changeable: hicdb.changeable,
        suspendable: hicdb.suspendable,
        deletable: hicdb.deletable,
    }
}

/// The index of the first order of a page: 0 without a touchdown point,
/// the one it names otherwise; `None` for a touchdown point the bank did
/// not issue.
fn first(touchdown: Option<&Touchdown>) -> Option<u32> {
    match touchdown {
        None => Some(0),
        Some(touchdown) => touchdown.as_str().strip_prefix(TOUCHDOWN_PREFIX)?.parse().ok().filter(|first| *first > 0),
    }
}

/// An order as `HICDB` lists it.
fn listed(scenario: &Scenario, order: &MockStandingOrder) -> Result<HicdbV1, EncodeError> {
    Ok(HicdbV1 {
        account: kti(scenario, &order.account)?,
        descriptor: order.document.descriptor().clone(),
        document: binary(order.document.xml())?,
        order_id: (!order.order_id.is_empty()).then(|| text(&order.order_id)).transpose()?,
        details: details(&order.schedule)?,
        suspension: order.suspension.as_ref().map(suspension).transpose()?,
        changeable: order.changeable,
        suspendable: order.suspendable,
        deletable: order.deletable,
    })
}

pub(crate) struct Modify;

impl Handler for Modify {
    fn transaction(&self) -> Transaction {
        Transaction::ModifyStandingOrder
    }

    /// `HICDNS` 1: everything may change, dated changes as the scenario
    /// says.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hicdns = HicdnsV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: ModifyParameters {
                max_scheduled_changes: num(u64::from(scenario.dated_standing_order_changes))?,
                min_lead_days: num(1)?,
                max_lead_days: num(360)?,
                creditor_account_changeable: true,
                creditor_changeable: true,
                amount_changeable: true,
                remittance_changeable: true,
                first_date_changeable: !scenario.standing_order_schedule_fixed,
                unit_changeable: !scenario.standing_order_schedule_fixed,
                rhythm_changeable: !scenario.standing_order_schedule_fixed,
                day_changeable: !scenario.standing_order_schedule_fixed,
                last_date_changeable: !scenario.standing_order_schedule_fixed,
                monthly_rhythms: MonthlyRhythms::all(),
                month_days: month_days(scenario)?,
                weekly_rhythms: Some(WeeklyRhythms::all()),
                weekdays: Some(Weekdays::all()),
            },
        };
        Ok(vec![deferred(hicdns, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcdn) = decode::<HkcdnV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(index) = find(cx, hkcdn.order_id.as_ref().map(|id| id.as_str()), |order| order.changeable) else {
            return Ok(());
        };
        let new_schedule = match &hkcdn.details {
            Some(details) => schedule(details),
            None => cx.standing_orders.get(index).map(|order| order.schedule.clone()),
        };
        let Some(new_schedule) = new_schedule else {
            refuse(cx, 9210, "Auftrag kann so nicht ausgeführt werden.");
            return Ok(());
        };
        let document = hkcdn.document.into_bytes();
        let Some(order) = cx.standing_orders.get_mut(index) else { return Ok(()) };
        order.document = SepaDocument::new(hkcdn.descriptor, document.clone());
        order.schedule = new_schedule;
        let (account, order_id) = (order.account.clone(), order.order_id.clone());
        execute(cx, Transaction::ModifyStandingOrder, account, document, "STO-CHANGE");
        amend(cx, |order| order.effective = hkcdn.execution_date);
        cx.answer.segment(cx.reference, 20, "Dauerauftrag geändert.");
        cx.answer.data(deferred(HicdnV1 { order_id: text(&order_id)?, old_order_id: None }, Some(cx.reference)));
        Ok(())
    }
}

/// The index of the order with `order_id`, if the bank holds it and
/// `allowed` does not forbid the request; otherwise the refusal is in the
/// answer.
fn find(
    cx: &mut Cx<'_>,
    order_id: Option<&str>,
    allowed: impl Fn(&MockStandingOrder) -> Option<bool>,
) -> Option<usize> {
    let index = cx.standing_orders.iter().position(|order| Some(order.order_id.as_str()) == order_id);
    match index {
        None => refuse(cx, 9210, "Dauerauftrag existiert nicht."),
        Some(index) if cx.standing_orders.get(index).and_then(&allowed) == Some(false) => {
            refuse(cx, 9010, "Der Dauerauftrag kann so nicht geändert werden.");
        }
        Some(index) => return Some(index),
    }
    None
}

pub(crate) struct Delete;

impl Handler for Delete {
    fn transaction(&self) -> Transaction {
        Transaction::DeleteStandingOrder
    }

    /// `HICDLS` 1 or 2 ([`Scenario::segment_versions`]): dated deletions
    /// and whether the order's data must be sent as the scenario says.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = DeleteParameters {
            min_lead_days: num(1)?,
            max_lead_days: num(360)?,
            scheduled_deletion: scenario.dated_standing_order_deletion,
            order_data_required: scenario.order_data_required,
        };
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::DeleteStandingOrder, &[1, 2]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                2 => {
                    let parameters = DeleteParametersV2 {
                        min_lead_days: parameters.min_lead_days,
                        max_lead_days: parameters.max_lead_days,
                        scheduled_deletion: parameters.scheduled_deletion,
                        order_data_required: parameters.order_data_required,
                        purpose_codes: None,
                        formats: Vec::new(),
                    };
                    deferred(HicdlsV2 { max_orders, min_signatures, security_class, parameters }, at)
                }
                _ => deferred(HicdlsV1 { max_orders, min_signatures, security_class, parameters }, at),
            })
            .collect())
    }

    /// Deletes the order at once, or keeps it until the date of a dated
    /// deletion; no data segment [Messages C.10.2.3.6].
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let deletion = match request.head().version {
            2 => decode::<HkcdlV2>(*request).map(|hkcdl| (hkcdl.order_id, hkcdl.execution_date, hkcdl.document)),
            _ => decode::<HkcdlV1>(*request).map(|hkcdl| (hkcdl.order_id, hkcdl.execution_date, hkcdl.document)),
        };
        let Ok((order_id, execution_date, document)) = deletion else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if cx.scenario.order_data_required && document.is_none() {
            refuse(cx, 9010, "Auftrag abgelehnt - Auftragsdaten fehlen.");
            return Ok(());
        }
        let Some(index) = find(cx, order_id.as_ref().map(|id| id.as_str()), |order| order.deletable) else {
            return Ok(());
        };
        let Some(account) = cx.standing_orders.get(index).map(|order| order.account.clone()) else { return Ok(()) };
        if execution_date.is_none() {
            cx.standing_orders.remove(index);
        }
        execute(cx, Transaction::DeleteStandingOrder, account, Vec::new(), "STO-DELETE");
        amend(cx, |order| order.effective = execution_date);
        cx.answer.segment(cx.reference, 20, "Dauerauftrag gelöscht.");
        Ok(())
    }
}

/// The days of the month the scenario allows for standing orders.
fn month_days(scenario: &Scenario) -> Result<MonthDays, EncodeError> {
    match &scenario.standing_order_days {
        Some(days) => MonthDays::only(days).map_err(|_| EncodeError::Invalid { field: "month_days" }),
        None => Ok(MonthDays::all()),
    }
}

/// Whether the day of a monthly `schedule` is one the scenario allows.
fn day_allowed(scenario: &Scenario, schedule: &StandingOrderSchedule) -> bool {
    match &scenario.standing_order_days {
        Some(days) if schedule.unit() == ScheduleUnit::Monthly => days.contains(&schedule.day()),
        _ => true,
    }
}
