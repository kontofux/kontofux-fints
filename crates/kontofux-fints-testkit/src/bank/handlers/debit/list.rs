//! Listing the pending direct debits: single debits (`HKDBS`, `HKBBS`)
//! [Messages C.10.2.5.4.5, C.10.2.5.4.6, C.10.2.6.2.4, C.10.2.6.2.5], cut
//! into pages of the scenario's size with touchdown points [Formals
//! B.6.3], and batches (`HKDMB`, `HKBMB`) [Messages C.10.3.2.2.4,
//! C.10.3.3.2.3], all at once.

use kontofux_fints::types::{SepaDescriptor, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::OrderId;
use kontofux_fints::v3::segment::business::debit::list::{
    DebitListParametersV1, DebitListParametersV2, HibbsV1, HibbsV2, HibbssV1, HibbssV2, HibmbV1, HibmbsV1, HidbsV1,
    HidbsV2, HidbssV1, HidbssV2, HidmbV1, HidmbsV1, HkbbsV1, HkbbsV2, HkbmbV1, HkdbsV1, HkdbsV2, HkdmbV1,
};
use kontofux_fints::v3::segment::business::instant::{CancellationCode, SepaOrderStatus};
use kontofux_fints::v3::segment::element::Bytes;
use kontofux_fints::v3::segment::group::{Btg, Kti};
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{Head, Named, binary, head, kti, num, refuse, text};
use super::DebitTransaction;
use crate::bank::debit::{MockDebitBatch, MockDirectDebit};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;

/// The touchdown points the bank issues: the index of the next debit.
const TOUCHDOWN_PREFIX: &str = "TESTKIT-DBS-";

/// The parameters of a listing: no limit may be given, a period where the
/// scenario allows it; no schemas of their own in version 2 (`HISPAS`
/// applies).
fn list(scenario: &Scenario) -> DebitListParametersV1 {
    DebitListParametersV1 { max_entries_allowed: false, period_allowed: scenario.debits.period_allowed }
}

/// `HKDBS`, `HKBBS`.
pub(super) struct Debits;

/// What a listing request of either scheme and version asks.
struct Asked {
    account: Kti,
    touchdown: Option<Touchdown>,
}

impl Debits {
    fn asked(b2b: bool, request: &RawSegment<'_, '_>) -> Option<Asked> {
        let asked = |account, touchdown| Asked { account, touchdown };
        match (b2b, request.head().version) {
            (false, 1) => decode::<HkdbsV1>(*request).ok().map(|s| asked(s.account, s.touchdown)),
            (false, _) => decode::<HkdbsV2>(*request).ok().map(|s| asked(s.account, s.touchdown)),
            (true, 1) => decode::<HkbbsV1>(*request).ok().map(|s| asked(s.account, s.touchdown)),
            (true, _) => decode::<HkbbsV2>(*request).ok().map(|s| asked(s.account, s.touchdown)),
        }
    }
}

impl DebitTransaction for Debits {
    /// `HIDBSS`/`HIBBSS` in the scenario's version.
    fn parameters(b2b: bool, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let period_allowed = scenario.debits.period_allowed;
        let v2 = || DebitListParametersV2 { max_entries_allowed: false, period_allowed, formats: Vec::new() };
        let (at, v1) = (Some(reference), list(scenario));
        Ok(vec![match (b2b, scenario.debits.version()) {
            (false, 1) => deferred(HidbssV1 { max_orders, min_signatures, security_class, parameters: v1 }, at),
            (false, _) => deferred(HidbssV2 { max_orders, min_signatures, security_class, parameters: v2() }, at),
            (true, 1) => deferred(HibbssV1 { max_orders, min_signatures, security_class, parameters: v1 }, at),
            (true, _) => deferred(HibbssV2 { max_orders, min_signatures, security_class, parameters: v2() }, at),
        }])
    }

    fn page(b2b: bool, request: &RawSegment<'_, '_>) -> u32 {
        Debits::asked(b2b, request).map_or(1, |asked| first(asked.touchdown.as_ref()).map_or(0, |first| first + 1))
    }

    /// One `HIDBS`/`HIBBS` per pending debit of the account and scheme, at
    /// most the scenario's number per answer; 3040 with the touchdown point
    /// of the next page, 3010 for an account without pending debits.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Some(asked) = Debits::asked(b2b, request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let named = Named::International(asked.account);
        let debits: Vec<MockDirectDebit> =
            cx.debits.pending.iter().filter(|debit| debit.b2b == b2b && named.is(&debit.account)).cloned().collect();
        let Some(start) = first(asked.touchdown.as_ref()).and_then(|first| usize::try_from(first).ok()) else {
            refuse(cx, 9210, "Aufsetzpunkt ungültig.");
            return Ok(());
        };
        if debits.is_empty() {
            cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
            return Ok(());
        }
        let size = cx.scenario.debits.per_page.unwrap_or(debits.len()).max(1);
        let end = start.saturating_add(size).min(debits.len());
        for debit in debits.get(start..end).unwrap_or_default() {
            let listed = listed(cx.scenario, debit, b2b, request.head().version, cx.reference)?;
            cx.answer.data(listed);
        }
        if end < debits.len() {
            let more = Code::new(3040, "Es liegen weitere Informationen vor.");
            cx.answer.segment_code(cx.reference, more.parameters([format!("{TOUCHDOWN_PREFIX}{end}")]));
        } else {
            cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        }
        Ok(())
    }
}

/// The index of the first debit of a page: 0 without a touchdown point,
/// the one it names otherwise; `None` for a touchdown point the bank did
/// not issue.
fn first(touchdown: Option<&Touchdown>) -> Option<u32> {
    match touchdown {
        None => Some(0),
        Some(touchdown) => touchdown.as_str().strip_prefix(TOUCHDOWN_PREFIX)?.parse().ok().filter(|first| *first > 0),
    }
}

/// A pending debit as the listing of `version` shows it: version 1 with
/// "Auftrag löschbar/änderbar", version 2 with the C-code 3 (Delete) for a
/// deletable debit, "Auftrag änderbar" and the state 1 ("in Terminierung").
/// A debit with an empty id is listed without one.
fn listed(
    scenario: &Scenario,
    debit: &MockDirectDebit,
    b2b: bool,
    version: u16,
    at: u16,
) -> Result<Deferred, EncodeError> {
    let account = kti(scenario, &debit.account)?;
    let descriptor: SepaDescriptor = debit.document.descriptor().clone();
    let document: Bytes = binary(debit.document.xml())?;
    let order_id: Option<OrderId> = if debit.order_id.is_empty() { None } else { Some(text(&debit.order_id)?) };
    let (deletable, changeable, at) = (debit.deletable, debit.changeable, Some(at));
    let cancellation = (deletable == Some(true)).then_some(CancellationCode::Delete);
    let status = Some(SepaOrderStatus::Scheduled);
    Ok(match (b2b, version) {
        (false, 1) => deferred(HidbsV1 { account, descriptor, document, order_id, deletable, changeable }, at),
        (false, _) => {
            deferred(HidbsV2 { account, descriptor, document, order_id, cancellation, changeable, status }, at)
        }
        (true, 1) => deferred(HibbsV1 { account, descriptor, document, order_id, deletable, changeable }, at),
        (true, _) => {
            deferred(HibbsV2 { account, descriptor, document, order_id, cancellation, changeable, status }, at)
        }
    })
}

/// `HKDMB`, `HKBMB`.
pub(super) struct Batches;

impl DebitTransaction for Batches {
    /// `HIDMBS`/`HIBMBS` 1.
    fn parameters(b2b: bool, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let (at, parameters) = (Some(reference), list(scenario));
        Ok(vec![match b2b {
            false => deferred(HidmbsV1 { max_orders, min_signatures, security_class, parameters }, at),
            true => deferred(HibmbsV1 { max_orders, min_signatures, security_class, parameters }, at),
        }])
    }

    /// One `HIDMB`/`HIBMB` per pending batch of the account and scheme,
    /// collected within the period asked for; 3010 for an account without.
    fn handle(b2b: bool, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let asked = match b2b {
            false => decode::<HkdmbV1>(*request).map(|s| (s.account, s.from, s.until)),
            true => decode::<HkbmbV1>(*request).map(|s| (s.account, s.from, s.until)),
        };
        let Ok((account, from, until)) = asked else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let named = Named::International(account);
        let within = |batch: &MockDebitBatch| {
            from.is_none_or(|from| batch.collection >= from) && until.is_none_or(|until| batch.collection <= until)
        };
        let batches: Vec<MockDebitBatch> = cx
            .debits
            .batches
            .iter()
            .filter(|batch| batch.b2b == b2b && named.is(&batch.account) && within(batch))
            .cloned()
            .collect();
        if batches.is_empty() {
            cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
            return Ok(());
        }
        for batch in &batches {
            let listed = listed_batch(cx.scenario, batch, Some(cx.reference))?;
            cx.answer.data(listed);
        }
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        Ok(())
    }
}

/// A pending batch as `HIDMB`/`HIBMB` lists it: by its totals.
fn listed_batch(scenario: &Scenario, batch: &MockDebitBatch, at: Option<u16>) -> Result<Deferred, EncodeError> {
    let order_id: OrderId = text(&batch.order_id)?;
    let account = kti(scenario, &batch.account)?;
    let (submitted, collection, count) = (batch.submitted, batch.collection, num(u64::from(batch.count))?);
    let total = Btg { value: batch.total.value, currency: batch.total.currency };
    Ok(match batch.b2b {
        false => deferred(HidmbV1 { order_id, account, submitted, collection, count, total }, at),
        true => deferred(HibmbV1 { order_id, account, submitted, collection, count, total }, at),
    })
}
