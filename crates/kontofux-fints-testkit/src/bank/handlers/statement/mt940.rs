//! `HKKAZ` versions 5, 6 and 7: MT940 fragments in `HIKAZ`
//! [HBCI 2.2 VII.2.1.1; Messages C.2.1.1.1.1, C.2.1.1.1.2].

use kontofux_fints::types::{Date, Touchdown};
use kontofux_fints::v3::segment::business::statement::{
    HikazV5, HikazV6, HikazV7, HikazsV5, HikazsV6, HikazsV7, HkkazV5, HkkazV6, HkkazV7, StatementParameters,
};
use kontofux_fints::v3::segment::{EncodeError, SegmentError};
use kontofux_fints::v3::wire::RawSegment;

use super::super::common::{Head, Named, head};
use super::super::{Cx, Handler};
use super::{binary, page, page_number, refuse, retention_days, statement_of};
use crate::bank::account::StatementFormat;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

pub(crate) struct Mt940;

/// What the bank reads from `HKKAZ`.
struct Asked {
    named: Named,
    touchdown: Option<Touchdown>,
    until: Option<Date>,
}

fn read(request: &RawSegment<'_, '_>) -> Result<Asked, SegmentError> {
    match request.head().version {
        5 => decode::<HkkazV5>(*request).map(|hkkaz| Asked {
            named: Named::National(hkkaz.account),
            touchdown: hkkaz.touchdown,
            until: hkkaz.to,
        }),
        6 => decode::<HkkazV6>(*request).map(|hkkaz| Asked {
            named: Named::National(hkkaz.account),
            touchdown: hkkaz.touchdown,
            until: hkkaz.to,
        }),
        _ => decode::<HkkazV7>(*request).map(|hkkaz| Asked {
            named: Named::International(hkkaz.account),
            touchdown: hkkaz.touchdown,
            until: hkkaz.to,
        }),
    }
}

impl Handler for Mt940 {
    fn transaction(&self) -> Transaction {
        Transaction::StatementMt940
    }

    /// `HIKAZS` in the scenario's versions (default 7): neither "Maximale
    /// Anzahl Einträge" nor "Alle Konten" allowed [HBCI 2.2 VII.2.1.1;
    /// Messages C.2.1.1.1.1, C.2.1.1.1.2].
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = StatementParameters {
            retention_days: retention_days()?,
            max_entries_allowed: false,
            all_accounts_allowed: false,
        };
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::StatementMt940, &[5, 6, 7]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                5 => deferred(HikazsV5 { max_orders, min_signatures, parameters: parameters.clone() }, at),
                6 => deferred(
                    HikazsV6 { max_orders, min_signatures, security_class, parameters: parameters.clone() },
                    at,
                ),
                _ => deferred(
                    HikazsV7 { max_orders, min_signatures, security_class, parameters: parameters.clone() },
                    at,
                ),
            })
            .collect())
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        read(request).map_or(1, |asked| page_number(asked.touchdown.as_ref()))
    }

    /// `HIKAZ` in the version of the request with the page's fragment.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(asked) = read(request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let statement = statement_of(cx.scenario, &asked.named, |format| matches!(format, StatementFormat::Mt940));
        let Some(page) = page(cx, statement, asked.touchdown.as_ref(), asked.until) else { return Ok(()) };
        let booked = binary(&page.documents.concat())?;
        let pending = page.pending.map(binary).transpose()?;
        let at = Some(cx.reference);
        cx.answer.data(match request.head().version {
            5 => deferred(HikazV5 { booked, pending }, at),
            6 => deferred(HikazV6 { booked, pending }, at),
            _ => deferred(HikazV7 { booked, pending }, at),
        });
        Ok(())
    }
}
