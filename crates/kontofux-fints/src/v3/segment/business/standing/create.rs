//! SEPA-Dauerauftragseinrichtung: HKCDE, HICDE and HICDES in version 1
//! [Messages C.10.2.3.1].

use super::allowed::weekdays_with_weekly_rhythms;
use super::allowed::{MonthDays, MonthlyRhythms, Weekdays, WeeklyRhythms};
use super::details::StandingOrderDetails;
use crate::types::{SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter SEPA-Dauerauftrag einrichten, group version 1 [Messages D]:
    /// lead times and the schedules the bank allows for new orders.
    ///
    /// Wire form: `4:1:360:0102030612:01101520259899:01020408:12345`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct CreateParameters, check = create_rules {
        /// Maximale Anzahl Verwendungszweckzeilen (`num ..2`, M): superfluous,
        /// a client must not check it [Messages D].
        max_purpose_lines: Num<2> [M],
        /// Minimale Vorlaufzeit (`num ..4`, M): calendar days the order must be
        /// given before its first execution, at least 0.
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M): calendar days the order may be
        /// given before its first execution, at least the minimum.
        max_lead_days: Num<4> [M],
        /// Turnus in Monaten (`dig ..24`, M).
        monthly_rhythms: MonthlyRhythms [M],
        /// Ausführungstage pro Monat (`dig ..64`, M).
        month_days: MonthDays [M],
        /// Turnus in Wochen (`dig ..104`, O): absent if the bank runs no weekly
        /// orders.
        weekly_rhythms: Option<WeeklyRhythms> [O],
        /// Ausführungstage pro Woche (`dig ..7`, C: M if "Turnus in Wochen" is
        /// set, N otherwise).
        weekdays: Option<Weekdays> [O],
    }
}

crate::segment! {
    /// SEPA-Dauerauftrag einrichten, version 1: Messages C.10.2.3.1.
    pub struct HkcdeV1: "HKCDE" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the account to debit;
        /// IBAN and BIC as in `<DbtrAcct>` and `<DbtrAgt>` of the document.
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): the URN of the document's schema,
        /// one the bank lists in HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document.
        document: Bytes [M personal],
        /// Dauerauftragdetails (group version 3, M).
        details: StandingOrderDetails [M],
    }
}

crate::segment! {
    /// SEPA-Dauerauftragseinrichtung bestätigen, version 1: Messages
    /// C.10.2.3.1. Without an order id the client must list the orders
    /// (HKCDB) before changing or deleting the new one.
    pub struct HicdeV1: "HICDE" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, O): the bank's id of the new
        /// order, if it can assign one at once.
        order_id: Option<OrderId> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Dauerauftrag einrichten Parameter, version 1: Messages
    /// C.10.2.3.1.
    HicdesV1: "HICDES" version 1, CreateParameters
}

/// HKCDE, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkcde {
    /// Version 1.
    V1(HkcdeV1),
}

impl Family for Hkcde {
    const ID: SegmentId = SegmentId::from_static("HKCDE");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICDE, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicde {
    /// Version 1.
    V1(HicdeV1),
}

impl Family for Hicde {
    const ID: SegmentId = SegmentId::from_static("HICDE");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICDES, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicdes {
    /// Version 1.
    V1(HicdesV1),
}

impl Family for Hicdes {
    const ID: SegmentId = SegmentId::from_static("HICDES");
    const IMPLEMENTED: &'static [u16] = &[1];
}

fn create_rules(parameters: &CreateParameters, _: Direction) -> Result<(), Violation> {
    weekdays_with_weekly_rhythms(parameters.weekly_rhythms.is_some(), parameters.weekdays.is_some())
}
