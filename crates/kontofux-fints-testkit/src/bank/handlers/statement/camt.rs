//! `HKCAZ` version 1: complete camt.052 documents in `HICAZ`
//! [Messages C.2.3.1.1.1].

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::camt::{BookedCamt, CamtStatementParameters, HicazV1, HicazsV1, HkcazV1};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Named, head};
use super::super::{Cx, Handler};
use super::{binary, page, page_number, refuse, retention_days, statement_of};
use crate::bank::account::StatementFormat;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct Camt;

impl Handler for Camt {
    fn transaction(&self) -> Transaction {
        Transaction::StatementCamt
    }

    /// `HICAZS` 1 with the camt versions of the scenario; neither "Maximale
    /// Anzahl Einträge" nor "Alle Konten" allowed.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let hicazs = HicazsV1 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters: CamtStatementParameters {
                retention_days: retention_days()?,
                max_entries_allowed: false,
                all_accounts_allowed: false,
                formats: scenario.camt_schemas.clone(),
            },
        };
        Ok(vec![deferred(hicazs, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkcazV1>(*request).map_or(1, |hkcaz| page_number(hkcaz.touchdown.as_ref()))
    }

    /// `HICAZ` with the page's documents under the statement's schema. The
    /// request must name only versions of `HICAZS` ("gemäß BPD zugelassene
    /// Formate") and among them the statement's; otherwise 9210.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcaz) = decode::<HkcazV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let named = hkcaz.formats.0;
        cx.ledger.camt_schemas_named.push(named.clone());
        if named.iter().any(|format| !cx.scenario.camt_schemas.contains(format)) {
            refuse(cx, 9210, "camt-Format nicht zugelassen.");
            return Ok(());
        }
        let account = Named::International(hkcaz.account.clone());
        let statement = statement_of(cx.scenario, &account, |format| matches!(format, StatementFormat::Camt(_)));
        let schema = statement.and_then(|statement| match &statement.format {
            StatementFormat::Camt(schema) => Some(schema.clone()),
            StatementFormat::Mt940 => None,
        });
        if schema.as_ref().is_some_and(|schema| !named.contains(schema)) {
            refuse(cx, 9210, "camt-Format der Umsätze nicht angefragt.");
            return Ok(());
        }
        let (Some(page), Some(descriptor)) = (page(cx, statement, hkcaz.touchdown.as_ref(), hkcaz.to), schema) else {
            return Ok(());
        };
        let booked = page.documents.iter().map(|document| binary(document)).collect::<Result<_, _>>()?;
        let pending = page.pending.map(binary).transpose()?;
        let hicaz = HicazV1 { account: hkcaz.account, descriptor, booked: BookedCamt(booked), pending };
        cx.answer.data(deferred(hicaz, Some(cx.reference)));
        Ok(())
    }
}
