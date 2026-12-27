//! `HKVMK` version 1: the transactions not booked yet as MT942 in `HIVMK`
//! [Messages C.2.1.1.5].

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::pending::{HivmkV1, HivmksV1, HkvmkV1, PendingItemsParameters};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Head, Named, head};
use super::super::{Cx, Handler};
use super::{binary, page_at, page_number, refuse};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct Pending;

impl Handler for Pending {
    fn transaction(&self) -> Transaction {
        Transaction::PendingTransactions
    }

    /// `HIVMKS` 1: neither "Maximale Anzahl Einträge" nor "Alle Konten"
    /// allowed.
    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = PendingItemsParameters { max_entries_allowed: false, all_accounts_allowed: false };
        Ok(vec![deferred(HivmksV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkvmkV1>(*request).map_or(1, |hkvmk| page_number(hkvmk.touchdown.as_ref()))
    }

    /// One `HIVMK` for each document of the page. A request for all
    /// accounts, which the parameters do not allow, is declined.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let hkvmk = match decode::<HkvmkV1>(*request) {
            Ok(hkvmk) if !hkvmk.all_accounts && hkvmk.max_entries.is_none() => hkvmk,
            _ => {
                refuse(cx, 9010, "Auftrag abgelehnt.");
                return Ok(());
            }
        };
        let account = Named::National(hkvmk.account);
        let scenario = cx.scenario;
        let pages = scenario.pending_items.iter().find(|items| account.is(&items.account));
        let pages = pages.map(|items| items.pages.as_slice()).unwrap_or_default();
        let Some((_, documents)) = page_at(cx, pages, hkvmk.touchdown.as_ref()) else { return Ok(()) };
        for document in documents {
            cx.answer.data(deferred(HivmkV1 { pending: binary(document)? }, Some(cx.reference)));
        }
        Ok(())
    }
}
