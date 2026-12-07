//! SEPA-Dauerauftragsänderung: HKCDN, HICDN and HICDNS in version 1
//! [Messages C.10.2.3.2].
//!
//! Every change sends the complete new pain.001 document, in the schema the
//! bank used when it listed the order (HICDB). The order id and the
//! debtor's account cannot be changed.

use super::allowed::weekdays_with_weekly_rhythms;
use super::allowed::{MonthDays, MonthlyRhythms, Weekdays, WeeklyRhythms};
use super::details::StandingOrderDetails;
use crate::types::{Date, SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter SEPA-Dauerauftrag ändern, group version 1 [Messages D]: which
    /// parts of an order may change, lead times and the allowed schedules,
    /// which may differ from those for new orders [Messages C.10.2.3.2].
    ///
    /// Wire form: `1:1:360:J:J:J:J:N:N:N:J:J:0102030612:01101520259899`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct ModifyParameters, check = modify_rules {
        /// Anzahl terminierter Änderungen (`num 1`, M): pending changes allowed
        /// per order; 0 none (changes apply from the next execution), 9 no
        /// limit.
        max_scheduled_changes: Num<1> [M],
        /// Minimale Vorlaufzeit (`num ..4`, M): calendar days.
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M): calendar days.
        max_lead_days: Num<4> [M],
        /// CreditorAccount/Agent änderbar (`jn`, M).
        creditor_account_changeable: bool [M],
        /// Creditor änderbar (`jn`, M).
        creditor_changeable: bool [M],
        /// InstructedAmount änderbar (`jn`, M).
        amount_changeable: bool [M],
        /// RemittanceInformation änderbar (`jn`, M).
        remittance_changeable: bool [M],
        /// Erstes Ausführungsdatum änderbar (`jn`, M).
        first_date_changeable: bool [M],
        /// Zeiteinheit änderbar (`jn`, M).
        unit_changeable: bool [M],
        /// Turnus änderbar (`jn`, M).
        rhythm_changeable: bool [M],
        /// Ausführungstag änderbar (`jn`, M).
        day_changeable: bool [M],
        /// Letztes Ausführungsdatum änderbar (`jn`, M).
        last_date_changeable: bool [M],
        /// Turnus in Monaten (`dig ..24`, M).
        monthly_rhythms: MonthlyRhythms [M],
        /// Ausführungstage pro Monat (`dig ..64`, M).
        month_days: MonthDays [M],
        /// Turnus in Wochen (`dig ..104`, O).
        weekly_rhythms: Option<WeeklyRhythms> [O],
        /// Ausführungstage pro Woche (`dig ..7`, C: M if "Turnus in Wochen" is
        /// set, N otherwise).
        weekdays: Option<Weekdays> [O],
    }
}

crate::segment! {
    /// SEPA-Dauerauftrag ändern, version 1: Messages C.10.2.3.2.
    ///
    /// The conditions of elements 5 to 7 depend on the bank's parameters
    /// ("Anzahl terminierter Änderungen", which details may change) and on
    /// whether the bank assigned an order id: the operation checks them,
    /// the codec cannot.
    pub struct HkcdnV1: "HKCDN" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the debited account,
        /// unchanged.
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): the schema of the listed order.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the complete new document.
        document: Bytes [M personal],
        /// Ausführungsdatum (`dat`, C: O if "Anzahl terminierter
        /// Änderungen" (BPD) >= 1, N otherwise): when a scheduled change
        /// takes effect; absent for the next execution.
        execution_date: Option<Date> [C],
        /// Auftragsidentifikation (`an ..99`, C: M if the bank assigned
        /// one, N otherwise).
        order_id: Option<OrderId> [C],
        /// Dauerauftragdetails (group version 3, C: M if "Anzahl
        /// terminierter Änderungen" (BPD) <= 1, or if it is > 1 and the
        /// details cannot change, or if it is > 1, they can change and they
        /// do; N otherwise).
        details: Option<StandingOrderDetails> [C],
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsänderung bestätigen, version 1: Messages
    /// C.10.2.3.2. With a new id the client updates its copy of the order.
    pub struct HicdnV1: "HICDN" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, M): the order's id from now on.
        order_id: OrderId [M],
        /// Auftragsidentifikation alt (`an ..99`, O): the id before the
        /// change, if the bank assigned a new one.
        old_order_id: Option<OrderId> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Dauerauftrag ändern Parameter, version 1: Messages C.10.2.3.2.
    HicdnsV1: "HICDNS" version 1, ModifyParameters
}

/// HKCDN, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkcdn {
    /// Version 1.
    V1(HkcdnV1),
}

impl Family for Hkcdn {
    const ID: SegmentId = SegmentId::from_static("HKCDN");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICDN, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicdn {
    /// Version 1.
    V1(HicdnV1),
}

impl Family for Hicdn {
    const ID: SegmentId = SegmentId::from_static("HICDN");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICDNS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicdns {
    /// Version 1.
    V1(HicdnsV1),
}

impl Family for Hicdns {
    const ID: SegmentId = SegmentId::from_static("HICDNS");
    const IMPLEMENTED: &'static [u16] = &[1];
}

fn modify_rules(parameters: &ModifyParameters, _: Direction) -> Result<(), Violation> {
    weekdays_with_weekly_rhythms(parameters.weekly_rhythms.is_some(), parameters.weekdays.is_some())
}
