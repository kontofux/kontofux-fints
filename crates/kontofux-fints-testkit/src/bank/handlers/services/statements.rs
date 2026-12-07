//! Electronic statements at the mock bank: as PDF (`HKEKP` 2), in a
//! bank-chosen format (`HKEKA` 6) and as camt.053 (`HKECA` 1) [Messages
//! C.2.1.1.3, C.2.3.1.2.1, C.2.5]; their overview and acknowledgement are
//! in `overview`.
//!
//! Without a number a request delivers every statement of the account not
//! fetched yet (or, where it must be acknowledged, not acknowledged yet),
//! at most the scenario's number per answer with a touchdown
//! point for the rest [Formals B.6.3]; with one it delivers that statement,
//! fetched or not. Where the bank requires acknowledgements, or a statement
//! has a receipt code, the statements of an answer wait for their `HKQTG`
//! in the very next message of the dialog; an acknowledgement anywhere else
//! is refused and counted.

use kontofux_fints::transport::http;
use kontofux_fints::types::{SepaDescriptor, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::electronic::camt::{CamtStatementParameters, HiecaV1, HiecasV1, HkecaV1};
use kontofux_fints::v3::segment::business::electronic::pdf::{HiekpV2, HiekpsV2, HkekpV2, PdfParametersV2};
use kontofux_fints::v3::segment::business::electronic::statement::{HiekaV6, HiekasV6, HkekaV6};
use kontofux_fints::v3::segment::business::electronic::{ReportPeriod, StatementFormatCode, StatementParameters};
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Named, binary, head, num, refuse, text};
use super::super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::services::{Delivery, HeldStatement};
use crate::bank::transaction::Transaction;
use crate::fixtures;

/// The touchdown points of the statements: `EKS` and the next page.
const TOUCHDOWN_PREFIX: &str = "EKS";

/// The camt.053 schema the bank delivers statements in.
const CAMT_053: &str = "urn:iso:std:iso:20022:tech:xsd:camt.053.001.08";

/// Which statements a request asks for.
struct Request {
    account: Kti,
    number: Option<u32>,
    year: Option<u16>,
    touchdown: Option<Touchdown>,
}

/// The page a touchdown point names: 1 without one, 0 for one the bank did
/// not issue.
fn page_of(touchdown: Option<&Touchdown>) -> u32 {
    match touchdown {
        None => 1,
        Some(touchdown) => touchdown
            .as_str()
            .strip_prefix(TOUCHDOWN_PREFIX)
            .and_then(|page| page.parse().ok())
            .filter(|page| *page > 1)
            .unwrap_or(0),
    }
}

/// The statements `request` asks for, by their index in the bank's list.
fn selected(cx: &Cx<'_>, request: &Request) -> Vec<usize> {
    let named = Named::International(request.account.clone());
    let wanted = |held: &HeldStatement| match request.number {
        Some(number) => held.statement.number == number && request.year.is_none_or(|year| year == held.statement.year),
        // A statement that waits for its acknowledgement counts as not
        // delivered: the bank delivers it again [Messages C.9.4].
        None => !held.fetched || (receipt_needed(cx.scenario, held) && !held.acknowledged),
    };
    let statements = cx.services.statements.iter().enumerate();
    statements.filter(|(_, held)| named.is(&held.statement.iban) && wanted(held)).map(|(index, _)| index).collect()
}

/// Delivers what `request` asks for, each statement written by `write`
/// with the reference of the answer;
/// records the delivery and what waits for its acknowledgement.
fn deliver(
    cx: &mut Cx<'_>,
    request: &Request,
    write: impl Fn(&Scenario, &HeldStatement, u16) -> Result<Deferred, EncodeError>,
) -> Result<(), EncodeError> {
    let page = page_of(request.touchdown.as_ref());
    if page == 0 {
        refuse(cx, 9210, "Aufsetzpunkt ungültig.");
        return Ok(());
    }
    let selected = selected(cx, request);
    if selected.is_empty() {
        cx.answer.segment(cx.reference, 3010, "Keine neuen Kontoauszüge vorhanden.");
        return Ok(());
    }
    let size = cx.scenario.services.statements_per_page.unwrap_or(selected.len()).max(1);
    let mut receipts = Vec::new();
    for index in selected.iter().take(size) {
        let Some(held) = cx.services.statements.get_mut(*index) else { continue };
        held.fetched = true;
        let held = held.clone();
        cx.answer.data(write(cx.scenario, &held, cx.reference)?);
        cx.ledger.services.statements_delivered.push(held.statement.number);
        if receipt_needed(cx.scenario, &held) {
            receipts.push((held.statement.number, held.statement.receipt_code.clone()));
        }
    }
    if let (Some((dialog, message)), false) = (cx.services.current.clone(), receipts.is_empty()) {
        cx.services.delivered = Some(Delivery { dialog, message, receipts });
    }
    if selected.len() > size {
        let more = Code::new(3040, "Es liegen weitere Kontoauszüge vor.");
        cx.answer.segment_code(cx.reference, more.parameters([format!("{TOUCHDOWN_PREFIX}{}", page + 1)]));
    } else {
        cx.answer.segment(cx.reference, 20, "Der Auftrag wurde ausgeführt.");
    }
    Ok(())
}

/// The period a statement covers, as the segments carry it.
fn period(held: &HeldStatement) -> ReportPeriod {
    ReportPeriod { start: held.statement.period.0, end: Some(held.statement.period.1) }
}

/// `HKEKP` 2 and `HIEKP` 2 [Messages C.2.5.2]: base64 encoded where the
/// scenario says so.
pub(crate) struct ElectronicStatementPdf;

impl Handler for ElectronicStatementPdf {
    fn transaction(&self) -> Transaction {
        Transaction::ElectronicStatementPdf
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let services = &scenario.services;
        let parameters = PdfParametersV2 {
            number_allowed: true,
            receipt_required: services.receipt_required,
            max_entries_allowed: false,
            base64: services.pdf_base64,
        };
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        Ok(vec![deferred(HiekpsV2 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkekpV2>(*request).map_or(1, |hkekp| page_of(hkekp.touchdown.as_ref()))
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkekp) = decode::<HkekpV2>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let request = Request {
            account: hkekp.account,
            number: hkekp.number.and_then(|number| u32::try_from(number.get()).ok()),
            year: hkekp.year.and_then(|year| u16::try_from(year.get()).ok()),
            touchdown: hkekp.touchdown,
        };
        deliver(cx, &request, hiekp)
    }
}

fn hiekp(scenario: &Scenario, held: &HeldStatement, reference: u16) -> Result<Deferred, EncodeError> {
    let statement = &held.statement;
    let document = match scenario.services.pdf_base64 {
        true => http::encode(&statement.document),
        false => statement.document.clone(),
    };
    let hiekp = HiekpV2 {
        booked: binary(&document)?,
        period: period(held),
        created: Some(statement.period.1),
        year: Some(num(u64::from(statement.year))?),
        number: Some(num(u64::from(statement.number))?),
        iban: Some(statement.iban.clone()),
        bic: None,
        name: Some(text(fixtures::HOLDER)?),
        name2: None,
        name_suffix: None,
        file_name: statement.file_name.as_deref().map(text).transpose()?,
        receipt_code: statement.receipt_code.as_deref().map(binary).transpose()?,
    };
    Ok(deferred(hiekp, Some(reference)))
}

/// `HKEKA` 6 and `HIEKA` 6 [Messages C.2.1.1.3.6]: MT940 or printable.
pub(crate) struct ElectronicStatement;

impl Handler for ElectronicStatement {
    fn transaction(&self) -> Transaction {
        Transaction::ElectronicStatement
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let parameters = StatementParameters {
            number_allowed: true,
            receipt_required: scenario.services.receipt_required,
            // A bank that wants receipts lets the client limit the entries
            // to what one acknowledgement message holds (the mock ignores
            // the limit).
            max_entries_allowed: scenario.services.receipt_required,
            formats: vec![StatementFormatCode::Mt940, StatementFormatCode::Printable],
        };
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        Ok(vec![deferred(HiekasV6 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkekaV6>(*request).map_or(1, |hkeka| page_of(hkeka.touchdown.as_ref()))
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkeka) = decode::<HkekaV6>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let format = hkeka.format.unwrap_or(StatementFormatCode::Printable);
        let request = Request {
            account: hkeka.account,
            number: hkeka.number.and_then(|number| u32::try_from(number.get()).ok()),
            year: hkeka.year.and_then(|year| u16::try_from(year.get()).ok()),
            touchdown: hkeka.touchdown,
        };
        deliver(cx, &request, |_, held, reference| hieka(format, held, reference))
    }
}

fn hieka(format: StatementFormatCode, held: &HeldStatement, reference: u16) -> Result<Deferred, EncodeError> {
    let statement = &held.statement;
    let hieka = HiekaV6 {
        format,
        period: period(held),
        created: Some(statement.period.1),
        year: Some(num(u64::from(statement.year))?),
        number: Some(num(u64::from(statement.number))?),
        booked: binary(&statement.document)?,
        closing_info: None,
        terms: None,
        advertisement: None,
        iban: Some(statement.iban.clone()),
        bic: None,
        name: Some(text(fixtures::HOLDER)?),
        name2: None,
        name_suffix: None,
        receipt_code: statement.receipt_code.as_deref().map(binary).transpose()?,
        document_id: None,
    };
    Ok(deferred(hieka, Some(reference)))
}

/// `HKECA` 1 and `HIECA` 1 [Messages C.2.3.1.2.1]: camt.053.001.08.
pub(crate) struct ElectronicStatementCamt;

impl Handler for ElectronicStatementCamt {
    fn transaction(&self) -> Transaction {
        Transaction::ElectronicStatementCamt
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let parameters = CamtStatementParameters {
            number_allowed: true,
            receipt_required: scenario.services.receipt_required,
            max_entries_allowed: false,
            formats: vec![camt_053()?],
        };
        let (max_orders, min_signatures, security_class) = (head.max_orders, head.min_signatures, head.security_class);
        Ok(vec![deferred(HiecasV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkecaV1>(*request).map_or(1, |hkeca| page_of(hkeca.touchdown.as_ref()))
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkeca) = decode::<HkecaV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let request = Request {
            account: hkeca.account,
            number: hkeca.number.and_then(|number| u32::try_from(number.get()).ok()),
            year: hkeca.year.and_then(|year| u16::try_from(year.get()).ok()),
            touchdown: hkeca.touchdown,
        };
        deliver(cx, &request, |_, held, reference| hieca(held, reference))
    }
}

fn camt_053() -> Result<SepaDescriptor, EncodeError> {
    SepaDescriptor::new(CAMT_053).map_err(|_| EncodeError::Invalid { field: "descriptor" })
}

fn hieca(held: &HeldStatement, reference: u16) -> Result<Deferred, EncodeError> {
    let statement = &held.statement;
    let hieca = HiecaV1 {
        descriptor: camt_053()?,
        period: period(held),
        created: Some(statement.period.1),
        year: Some(num(u64::from(statement.year))?),
        number: Some(num(u64::from(statement.number))?),
        booked: binary(&statement.document)?,
        closing_info: None,
        terms: None,
        advertisement: None,
        iban: Some(statement.iban.clone()),
        bic: None,
        name: Some(text(fixtures::HOLDER)?),
        name2: None,
        name_suffix: None,
        receipt_code: statement.receipt_code.as_deref().map(binary).transpose()?,
    };
    Ok(deferred(hieca, Some(reference)))
}

/// Whether `held` must be acknowledged: the bank requires it, or the
/// statement carries a receipt code.
fn receipt_needed(scenario: &Scenario, held: &HeldStatement) -> bool {
    scenario.services.receipt_required || held.statement.receipt_code.is_some()
}
