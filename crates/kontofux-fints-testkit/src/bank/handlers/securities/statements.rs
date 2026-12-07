//! `HKWPD` 5 and 6 (holdings, MT 535) [Messages C.4.3.1] and `HKWDU` 4
//! and 5 (transactions, MT 536) [Messages C.4.3.2]: the depot's fragments, one
//! per page, each but the last with 3040 and the touchdown point of the
//! next [Formals B.6.3]; 3010 without any.

use kontofux_fints::types::Touchdown;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::securities::depot::{HiwpdV5, HiwpdV6, HkwpdV5, HkwpdV6};
use kontofux_fints::v3::segment::business::securities::turnovers::{HiwduV4, HiwduV5, HkwduV4, HkwduV5};
use kontofux_fints::v3::segment::group::Ktv;
use kontofux_fints::v3::wire::RawSegment;

use super::super::Cx;
use super::super::common::{binary, refuse};
use super::super::statement::{page_number, touchdown_of};
use super::{depot_of, unreadable};
use crate::bank::securities::MockDepot;
use crate::bank::server::reply::{Code, deferred};
use crate::bank::server::request::decode;

/// What a request asks for: the depot and the page.
struct Asked {
    depot: Ktv,
    touchdown: Option<Touchdown>,
}

fn holdings_request(request: &RawSegment<'_, '_>) -> Option<Asked> {
    match request.head().version {
        5 => decode::<HkwpdV5>(*request).ok().map(|hkwpd| Asked { depot: hkwpd.depot, touchdown: hkwpd.touchdown }),
        _ => decode::<HkwpdV6>(*request).ok().map(|hkwpd| Asked { depot: hkwpd.depot, touchdown: hkwpd.touchdown }),
    }
}

fn transactions_request(request: &RawSegment<'_, '_>) -> Option<Asked> {
    match request.head().version {
        4 => decode::<HkwduV4>(*request).ok().map(|hkwdu| Asked { depot: hkwdu.depot, touchdown: hkwdu.touchdown }),
        _ => decode::<HkwduV5>(*request).ok().map(|hkwdu| Asked { depot: hkwdu.depot, touchdown: hkwdu.touchdown }),
    }
}

/// The page an `HKWPD` asks for.
pub(super) fn holdings_page(request: &RawSegment<'_, '_>) -> u32 {
    holdings_request(request).map_or(1, |asked| page_number(asked.touchdown.as_ref()))
}

/// The page an `HKWDU` asks for.
pub(super) fn transactions_page(request: &RawSegment<'_, '_>) -> u32 {
    transactions_request(request).map_or(1, |asked| page_number(asked.touchdown.as_ref()))
}

/// `HIWPD` with the page's MT 535 fragment.
pub(super) fn holdings(cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
    let Some(asked) = holdings_request(request) else { return unreadable(cx) };
    let Some(fragment) = fragment(cx, asked, |depot| &depot.holdings) else { return Ok(()) };
    let (holdings, at) = (binary(&fragment)?, Some(cx.reference));
    cx.answer.data(match request.head().version {
        5 => deferred(HiwpdV5 { holdings }, at),
        _ => deferred(HiwpdV6 { holdings }, at),
    });
    Ok(())
}

/// `HIWDU` with the page's MT 536 fragment.
pub(super) fn transactions(cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
    let Some(asked) = transactions_request(request) else { return unreadable(cx) };
    let Some(fragment) = fragment(cx, asked, |depot| &depot.transactions) else { return Ok(()) };
    let (turnovers, at) = (binary(&fragment)?, Some(cx.reference));
    cx.answer.data(match request.head().version {
        4 => deferred(HiwduV4 { turnovers }, at),
        _ => deferred(HiwduV5 { turnovers }, at),
    });
    Ok(())
}

/// Writes the return codes of the page the request asks for and returns
/// its fragment; `None` for an account that is no depot (9210), a depot
/// without data (3010) or an unknown touchdown point (9210).
fn fragment(cx: &mut Cx<'_>, asked: Asked, pages: impl Fn(&MockDepot) -> &Vec<Vec<u8>>) -> Option<Vec<u8>> {
    let account = depot_of(cx, asked.depot)?;
    let depot = cx.scenario.securities.depots.iter().find(|depot| depot.account == account)?;
    let pages = pages(depot).clone();
    if pages.is_empty() {
        cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
        return None;
    }
    let number = page_number(asked.touchdown.as_ref());
    let index = usize::try_from(number).ok().and_then(|number| number.checked_sub(1));
    let Some((index, fragment)) = index.and_then(|index| Some((index, pages.get(index)?))) else {
        refuse(cx, 9210, "Aufsetzpunkt ungültig.");
        return None;
    };
    if index.saturating_add(1) < pages.len() {
        let more = Code::new(3040, "Es liegen weitere Informationen vor.");
        cx.answer.segment_code(cx.reference, more.parameters([touchdown_of(number.saturating_add(1))]));
    } else {
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
    }
    Some(fragment.clone())
}
