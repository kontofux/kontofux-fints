//! The securities business [Messages C.4]: `HKWPD` (holdings), `HKWDU`
//! (transactions), `HKWPO` (order), `HKWSO` (order status), `HKWOA`
//! (change), `HKWPS` (cancellation).
//!
//! What the bank does is described in `bank::securities`; the requests are
//! read in [`statements`] (holdings, transactions), [`orders`] (orders)
//! and [`states`] (order status, change, cancellation).
//!
//! The parameters:
//!
//! - `HIWPDS` 6 (or 5, [`Scenario::segment_versions`]): "Eingabe Anzahl Einträge erlaubt" `N`, the currency as the
//!   scenario says, "Kursqualität wählbar" `J`;
//! - `HIWDUS` 5 (or 4): "Speicherzeitraum" 365 days;
//! - `HIWPOS` 5: region 0, important information mandatory exactly with
//!   [`Scenario::important_information`], clearing account rule 4, the
//!   clearing account mandatory as the scenario says, no telephone, the
//!   exchanges `XETR;XFRA`, limits `MAKT;LMTO;STOP`, time limits
//!   `GDAY;GTMO`, no number of entries, the ex-ante PDF not base64;
//! - `HIWSOS` 5: own orders selectable, order copies as the scenario says,
//!   90 days back, every query allowed;
//! - `HIWOAS` 4: the kind of limit (`LMTO;STOP`), the price and stop limits,
//!   the time limit and the quantity are changeable; the second price
//!   limit, the trailing distance, the kind of time limit and the clearing
//!   account are not; no telephone;
//! - `HIWPSS` 3: the depot required.

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::securities::cancel::{CancellationParameters, HiwpssV3};
use kontofux_fints::v3::segment::business::securities::change::{ChangeParameters, ClearingAccountChange, HiwoasV4};
use kontofux_fints::v3::segment::business::securities::depot::{DepotStatementParameters, HiwpdsV5, HiwpdsV6};
use kontofux_fints::v3::segment::business::securities::order::{
    ClearingAccountRule, HiwposV5, OrderParameters, Region,
};
use kontofux_fints::v3::segment::business::securities::status::{HiwsosV5, OrderStatusParameters};
use kontofux_fints::v3::segment::business::securities::turnovers::{DepotTurnoverParameters, HiwdusV4, HiwdusV5};
use kontofux_fints::v3::wire::RawSegment;

mod orders;
mod statements;
mod states;

use kontofux_fints::types::Iban;
use kontofux_fints::v3::segment::group::Ktv;

use super::common::{Head, Named, head, num, refuse, text};
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::transaction::Transaction;

/// `HKWPD` [Messages C.4.3.1].
pub(crate) struct DepotStatement;
/// `HKWDU` [Messages C.4.3.2].
pub(crate) struct DepotTransactions;
/// `HKWPO` [Messages C.4.1.2.3].
pub(crate) struct SecuritiesOrder;
/// `HKWSO` [Messages C.4.2.2.3].
pub(crate) struct SecuritiesOrderStatus;
/// `HKWOA` [Messages C.4.1.3.2].
pub(crate) struct ChangeSecuritiesOrder;
/// `HKWPS` [Messages C.4.1.4].
pub(crate) struct CancelSecuritiesOrder;

/// The scenario's depot that `ktv` names; `None` after declining the
/// request with 9210 "Konto ist kein Depotkonto" [Messages C.4.3.1].
fn depot_of(cx: &mut Cx<'_>, ktv: Ktv) -> Option<Iban> {
    let named = Named::National(ktv);
    let found = cx.scenario.securities.depots.iter().find(|depot| named.is(&depot.account));
    let depot = found.map(|depot| depot.account.clone());
    if depot.is_none() {
        refuse(cx, 9210, "Konto ist kein Depotkonto.");
    }
    depot
}

/// A request the bank cannot read: declined with 9010.
fn unreadable(cx: &mut Cx<'_>) -> Result<(), EncodeError> {
    refuse(cx, 9010, "Auftrag abgelehnt.");
    Ok(())
}

/// Whether the bank's important information is mandatory for orders.
pub(super) fn information_mandatory(scenario: &Scenario) -> bool {
    scenario.securities.information.is_some()
}

impl Handler for DepotStatement {
    fn transaction(&self) -> Transaction {
        Transaction::DepotStatement
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = DepotStatementParameters {
            max_entries_allowed: false,
            currency_selectable: scenario.securities.currency_selectable,
            price_quality_selectable: true,
        };
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::DepotStatement, &[5, 6]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                5 => deferred(HiwpdsV5 { max_orders, min_signatures, parameters }, at),
                _ => deferred(HiwpdsV6 { max_orders, min_signatures, security_class, parameters }, at),
            })
            .collect())
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        statements::holdings_page(request)
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        statements::holdings(cx, request)
    }
}

impl Handler for DepotTransactions {
    fn transaction(&self) -> Transaction {
        Transaction::DepotTransactions
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = DepotTurnoverParameters { retention_days: num(365)? };
        let at = Some(reference);
        let versions = scenario.versions_of(Transaction::DepotTransactions, &[4, 5]);
        Ok(versions
            .into_iter()
            .map(|version| match version {
                4 => deferred(HiwdusV4 { max_orders, min_signatures, parameters }, at),
                _ => deferred(HiwdusV5 { max_orders, min_signatures, security_class, parameters }, at),
            })
            .collect())
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        statements::transactions_page(request)
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        statements::transactions(cx, request)
    }
}

impl Handler for SecuritiesOrder {
    fn transaction(&self) -> Transaction {
        Transaction::SecuritiesOrder
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = OrderParameters {
            region: Region::Any,
            information_mandatory: information_mandatory(scenario),
            clearing_account_rule: ClearingAccountRule::BuyInternalSellInternal,
            clearing_account_mandatory: scenario.securities.clearing_account_required,
            phone_mandatory: false,
            exchanges: Some(text("XETR;XFRA")?),
            xetra_validity_days: None,
            floor_validity: None,
            max_order_value: None,
            limit_kinds: text("MAKT;LMTO;STOP")?,
            order_kinds: None,
            time_limits: text("GDAY;GTMO")?,
            max_entries_allowed: false,
            base64: false,
        };
        let hiwpos = HiwposV5 { max_orders, min_signatures, security_class, parameters };
        Ok(vec![deferred(hiwpos, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        orders::order(cx, request)
    }
}

impl Handler for SecuritiesOrderStatus {
    fn transaction(&self) -> Transaction {
        Transaction::SecuritiesOrderStatus
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = OrderStatusParameters {
            own_orders_selectable: true,
            details_allowed: scenario.securities.order_copies,
            lookback_days: Some(num(90)?),
            allowed_queries: Vec::new(),
        };
        let hiwsos = HiwsosV5 { max_orders, min_signatures, security_class, parameters };
        Ok(vec![deferred(hiwsos, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        states::status(cx, request)
    }
}

impl Handler for ChangeSecuritiesOrder {
    fn transaction(&self) -> Transaction {
        Transaction::ChangeSecuritiesOrder
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = ChangeParameters {
            limit_kind_changeable: true,
            limit_kinds: Some(text("LMTO;STOP")?),
            price_limit_changeable: true,
            stop_limit_changeable: true,
            second_price_limit_changeable: false,
            trailing_distance_changeable: false,
            time_limit_kind_changeable: false,
            time_limits: None,
            time_limit_changeable: true,
            clearing_account: ClearingAccountChange::No,
            phone_mandatory: false,
            nominal_changeable: true,
            information_mandatory: information_mandatory(scenario),
            max_order_value: None,
        };
        let hiwoas = HiwoasV4 { max_orders, min_signatures, security_class, parameters };
        Ok(vec![deferred(hiwoas, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        states::change(cx, request)
    }
}

impl Handler for CancelSecuritiesOrder {
    fn transaction(&self) -> Transaction {
        Transaction::CancelSecuritiesOrder
    }

    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters =
            CancellationParameters { depot_required: true, information_mandatory: information_mandatory(scenario) };
        let hiwpss = HiwpssV3 { max_orders, min_signatures, security_class, parameters };
        Ok(vec![deferred(hiwpss, Some(reference))])
    }

    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        states::cancel(cx, request)
    }
}
