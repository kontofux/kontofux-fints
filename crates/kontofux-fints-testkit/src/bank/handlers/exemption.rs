//! The user's exemption orders: list (`HKFRD`), submit (`HKFRA`), change
//! (`HKFRN`), delete (`HKFRL`) [Messages C.9.1]. The bank keeps what the
//! orders did while it runs.

use kontofux_fints::op::MaritalStatus;
use kontofux_fints::types::{Amount, Date, Iban, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::exemption::{
    ExemptionKindCode, ExemptionListParametersV1, ExemptionListParametersV2, HifraV1, HifrasV1, HifrdV2, HifrdV3,
    HifrdV4, HifrdsV2, HifrdsV3, HifrdsV4, HifrlsV1, HifrnsV1, HkfraV1, HkfrdV2, HkfrdV3, HkfrdV4, HkfrlV1, HkfrnV1,
    Institution, MaritalStatusCode,
};
use kontofux_fints::v3::segment::element::{Country, Num};
use kontofux_fints::v3::segment::group::{Btg, Kik, Ktv};
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, account_number, btg, entries_page, execute, head, list_page, num, record, refuse, text};
use super::{Cx, Handler};
use crate::bank::exemption::MockExemptionOrder;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;
use crate::fixtures;

const STATUSES: [(MaritalStatus, MaritalStatusCode); 6] = [
    (MaritalStatus::Single, MaritalStatusCode::Single),
    (MaritalStatus::MarriedJointly, MaritalStatusCode::MarriedJointly),
    (MaritalStatus::MarriedSeparately, MaritalStatusCode::MarriedSeparately),
    (MaritalStatus::Divorced, MaritalStatusCode::Divorced),
    (MaritalStatus::Separated, MaritalStatusCode::Separated),
    (MaritalStatus::Widowed, MaritalStatusCode::Widowed),
];

fn status_code(status: MaritalStatus) -> Option<MaritalStatusCode> {
    STATUSES.iter().find(|(known, _)| *known == status).map(|(_, code)| *code)
}

fn status_of(code: MaritalStatusCode) -> Option<MaritalStatus> {
    STATUSES.iter().find(|(_, known)| *known == code).map(|(status, _)| *status)
}

/// The bank as an answer names it.
fn own_bank() -> Result<Kik, EncodeError> {
    let bank = fixtures::bank_code();
    let country = Country::new(bank.country()).map_err(|_| EncodeError::Invalid { field: "bank" })?;
    Ok(Kik { country, code: Some(text(bank.code())?) })
}

/// The ledger's account of an order that belongs to the user: the first.
fn user_account(cx: &Cx<'_>) -> Option<Iban> {
    cx.scenario.accounts.first().map(|account| account.iban.clone())
}

fn amount(btg: Btg) -> Amount {
    Amount { value: btg.value, currency: btg.currency }
}

/// What an order said, as the ledger's document:
/// `amount|from|to|status|partner|submitted`.
fn written(
    amount: Option<Btg>,
    (from, to): (Option<Date>, Option<Date>),
    (status, partner): (MaritalStatusCode, Option<bool>),
    submitted: Option<Date>,
) -> Vec<u8> {
    let date = |date: Option<Date>| date.map(|date| date.to_string()).unwrap_or_default();
    let amount = amount.map(|btg| btg.value.to_string()).unwrap_or_default();
    let partner = partner.map(|partner| if partner { "J" } else { "N" }).unwrap_or_default();
    let status = status_of(status).map(|status| format!("{status:?}")).unwrap_or_default();
    format!("{amount}|{}|{}|{status}|{partner}|{}", date(from), date(to), date(submitted)).into_bytes()
}

/// Whether the partner agrees to a joint order: refused otherwise.
fn agreed(cx: &mut Cx<'_>, partner: Option<bool>) -> bool {
    let agreed = partner != Some(false);
    if !agreed {
        refuse(cx, 9210, "Einverständnis des Partners fehlt.");
    }
    agreed
}

/// `HKFRD`.
pub(crate) struct List;

/// What a request for the list names: the years, whether it asks for all
/// institutions, and the touchdown point.
struct ListRequest {
    years: Vec<Num<4>>,
    all: bool,
    touchdown: Option<Touchdown>,
}

fn list_request(request: &RawSegment<'_, '_>) -> Option<ListRequest> {
    Some(match request.head().version {
        2 => ListRequest { years: decode::<HkfrdV2>(*request).ok()?.years, all: false, touchdown: None },
        3 => ListRequest { years: decode::<HkfrdV3>(*request).ok()?.years, all: false, touchdown: None },
        _ => {
            let hkfrd = decode::<HkfrdV4>(*request).ok()?;
            ListRequest { years: hkfrd.years, all: hkfrd.all_institutions == Some(true), touchdown: hkfrd.touchdown }
        }
    })
}

/// Whether `order` is valid in one of `years`; any if none is named.
fn valid_in(order: &MockExemptionOrder, years: &[Num<4>]) -> bool {
    let first = u64::from(order.valid_from.year());
    let last = order.valid_to.map_or(u64::MAX, |date| u64::from(date.year()));
    years.is_empty() || years.iter().any(|year| (first..=last).contains(&year.get()))
}

impl Handler for List {
    fn transaction(&self) -> Transaction {
        Transaction::ExemptionOrders
    }

    /// `HIFRDS` in the scenario's versions (default 4).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let versions = scenario.versions_of(Transaction::ExemptionOrders, &[2, 3, 4]);
        versions
            .into_iter()
            .map(|version| {
                let Head { max_orders, min_signatures, security_class } = head()?;
                let at = Some(reference);
                Ok(match version {
                    2 => deferred(HifrdsV2 { max_orders, min_signatures, security_class }, at),
                    3 => {
                        let parameters = ExemptionListParametersV1 { account_allowed: false };
                        deferred(HifrdsV3 { max_orders, min_signatures, security_class, parameters }, at)
                    }
                    _ => {
                        let institution = |(id, name): &(u8, String)| {
                            Ok::<_, EncodeError>(Institution { id: num(u64::from(*id))?, name: text(name)? })
                        };
                        let parameters = ExemptionListParametersV2 {
                            account_allowed: false,
                            all_institutions_allowed: !scenario.institutions.is_empty(),
                            max_entries_allowed: false,
                            institutions: scenario.institutions.iter().map(institution).collect::<Result<_, _>>()?,
                        };
                        deferred(HifrdsV4 { max_orders, min_signatures, security_class, parameters }, at)
                    }
                })
            })
            .collect()
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        list_request(request).map_or(1, |request| list_page(request.touchdown.as_ref()))
    }

    /// One `HIFRD` per order, in the version of the request; certificates
    /// in version 4 only.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let version = request.head().version;
        let Some(ListRequest { years, all, touchdown }) = list_request(request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let first = cx.scenario.institutions.first().map(|(id, _)| *id);
        let asked = |order: &&MockExemptionOrder| {
            (all || order.institution.is_none() || order.institution == first)
                && (version >= 4 || order.amount.is_some())
                && valid_in(order, &years)
        };
        let orders: Vec<_> = cx.exemptions.iter().filter(asked).cloned().collect();
        for order in entries_page(cx, Transaction::ExemptionOrders, &orders, touchdown.as_ref()) {
            let hifrd = hifrd(&order, version, cx.reference)?;
            cx.answer.data(hifrd);
        }
        Ok(())
    }
}

/// `order` as `HIFRD` in `version`.
fn hifrd(order: &MockExemptionOrder, version: u16, reference: u16) -> Result<Deferred, EncodeError> {
    let at = Some(reference);
    let bank = Some(own_bank()?);
    let MockExemptionOrder { valid_from, valid_to, submitted, .. } = *order;
    // Version 2 knows no open end: the entry is that of one year.
    let year_end = Date::new(valid_from.year(), 12, 31).map_err(|_| EncodeError::Invalid { field: "valid_to" })?;
    let written = order.amount.as_ref().map(btg).transpose()?;
    let used = order.used.as_ref().map(btg).transpose()?;
    let order_id = if order.id_listed { Some(text(&order.id)?) } else { None };
    let marital_status = order.marital_status.and_then(status_code);
    let ktv = |iban: &Iban| {
        Ok::<_, EncodeError>(Ktv { number: text(account_number(iban))?, subaccount: None, bank: own_bank()? })
    };
    let accounts = order.accounts.iter().map(ktv).collect::<Result<Vec<_>, _>>()?;
    let missing = EncodeError::Missing { field: "amount" };
    Ok(match version {
        2 => {
            let amount = written.ok_or(missing)?;
            let valid_to = valid_to.or(Some(year_end));
            deferred(HifrdV2 { bank, valid_from, valid_to, amount, remaining: None, submitted, accounts }, at)
        }
        3 => {
            let amount = written.ok_or(missing)?;
            let remaining = None;
            deferred(
                HifrdV3 {
                    bank,
                    valid_from,
                    valid_to,
                    amount,
                    marital_status,
                    remaining,
                    used,
                    submitted,
                    order_id,
                    accounts,
                },
                at,
            )
        }
        _ => {
            let kind = if written.is_some() { ExemptionKindCode::Order } else { ExemptionKindCode::Certificate };
            let hifrd = HifrdV4 {
                bank,
                institution: order.institution.map(|id| num(u64::from(id))).transpose()?,
                kind,
                valid_from,
                valid_to,
                amount: written,
                marital_status,
                remaining: None,
                used,
                tax_office_number: None,
                submitted,
                order_id,
                accounts,
            };
            deferred(hifrd, at)
        }
    })
}

/// `HKFRA`.
pub(crate) struct Create;

impl Handler for Create {
    fn transaction(&self) -> Transaction {
        Transaction::CreateExemptionOrder
    }

    /// `HIFRAS` 1.
    fn parameters(&self, _: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        Ok(vec![deferred(HifrasV1 { max_orders, min_signatures, security_class }, Some(reference))])
    }

    /// Keeps the order and answers with its new id.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(order) = decode::<HkfraV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let HkfraV1 { valid_from, valid_to, marital_status, partner_consent, .. } = order;
        if !agreed(cx, partner_consent) {
            return Ok(());
        }
        let Some(own) = user_account(cx) else { return Ok(()) };
        let document =
            written(Some(order.amount), (Some(valid_from), valid_to), (marital_status, partner_consent), None);
        let id = execute(cx, Transaction::CreateExemptionOrder, own, document, "EXEMPT");
        let hifra = HifraV1 { order_id: Some(text(&id)?), amount: None, accounts: Vec::new() };
        let mut held = MockExemptionOrder::new(&id, amount(order.amount), valid_from);
        held.valid_to = valid_to;
        held.marital_status = status_of(marital_status);
        cx.exemptions.push(held);
        cx.answer.data(deferred(hifra, Some(cx.reference)));
        cx.answer.segment(cx.reference, 10, "Auftrag entgegengenommen.");
        Ok(())
    }
}

/// `HKFRN`.
pub(crate) struct Change;

impl Handler for Change {
    fn transaction(&self) -> Transaction {
        Transaction::ChangeExemptionOrder
    }

    /// `HIFRNS` 1.
    fn parameters(&self, _: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        Ok(vec![deferred(HifrnsV1 { max_orders, min_signatures, security_class }, Some(reference))])
    }

    /// Replaces what the bank holds under the id. An amount below what was
    /// used is refused.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(order) = decode::<HkfrnV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if !agreed(cx, order.partner_consent) {
            return Ok(());
        }
        let document = written(
            order.amount,
            (order.valid_from, order.valid_to),
            (order.marital_status, order.partner_consent),
            order.submitted,
        );
        let id = order.order_id.as_str().to_owned();
        let Some(held) = cx.exemptions.iter_mut().find(|held| held.id == id && held.amount.is_some()) else {
            refuse(cx, 9210, "Auftragsidentifikation unbekannt.");
            return Ok(());
        };
        let new = order.amount.map(amount).or(held.amount);
        // Amounts of the mock are in euros with at most two decimal places.
        let cents = |amount: Option<Amount>| {
            amount.map_or(0, |Amount { value, .. }| {
                (value.scale()..2).fold(i128::from(value.mantissa()), |mantissa, _| mantissa * 10)
            })
        };
        if cents(new) < cents(held.used) {
            refuse(cx, 9210, "Freistellungsbetrag bereits in Anspruch genommen.");
            return Ok(());
        }
        held.amount = new;
        held.valid_from = order.valid_from.unwrap_or(held.valid_from);
        held.valid_to = order.valid_to;
        held.marital_status = status_of(order.marital_status);
        if let Some(own) = user_account(cx) {
            record(cx, Transaction::ChangeExemptionOrder, own, document, &id);
        }
        cx.answer.segment(cx.reference, 20, "Freistellungsauftrag wurde geändert.");
        Ok(())
    }
}

/// `HKFRL`.
pub(crate) struct Delete;

impl Handler for Delete {
    fn transaction(&self) -> Transaction {
        Transaction::DeleteExemptionOrder
    }

    /// `HIFRLS` 1.
    fn parameters(&self, _: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        Ok(vec![deferred(HifrlsV1 { max_orders, min_signatures, security_class }, Some(reference))])
    }

    /// Deletes the order if the request describes it as the bank holds it
    /// ("Plausibilitätsprüfungen").
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(order) = decode::<HkfrlV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if !agreed(cx, order.partner_consent) {
            return Ok(());
        }
        let document = written(
            order.amount,
            (Some(order.valid_from), order.valid_to),
            (order.marital_status, order.partner_consent),
            order.submitted,
        );
        let id = order.order_id.as_str();
        let described = order.amount.map(amount);
        let fits = |held: &MockExemptionOrder| {
            held.id == id
                && held.valid_from == order.valid_from
                && held.valid_to == order.valid_to
                && described.is_none_or(|amount| held.amount == Some(amount))
                && held.marital_status.is_none_or(|status| status_code(status) == Some(order.marital_status))
        };
        let Some(index) = cx.exemptions.iter().position(fits) else {
            refuse(cx, 9210, "Freistellungsauftrag nicht vorhanden.");
            return Ok(());
        };
        cx.exemptions.remove(index);
        if let Some(own) = user_account(cx) {
            record(cx, Transaction::DeleteExemptionOrder, own, document, id);
        }
        cx.answer.segment(cx.reference, 20, "Freistellungsauftrag wurde gelöscht.");
        Ok(())
    }
}
