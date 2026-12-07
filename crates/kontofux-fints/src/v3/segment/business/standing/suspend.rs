//! SEPA-Dauerauftragsaussetzung: HKCDU, HICDU and HICDUS in versions 1
//! [Messages C.10.2.3.3] and 2 (\[CR0540\] A.1.1.1.3).
//!
//! A suspension names the listed order (its document, in the schema it was
//! listed in, its order id and its details) and the [`Suspension`]: from
//! when, until when or for how many executions, yearly or once, and
//! possibly a different amount paid meanwhile. It applies from the next
//! execution unless the bank allows a dated suspension ("Anzahl
//! terminierter Aussetzungen" >= 1), which then names its
//! "Ausführungsdatum". A suspension cannot be revoked as a rule; the
//! standard's way is another suspension of the same period with the
//! original amount as the "Abweichender Betrag".
//!
//! Version 2 carries Dauerauftragdetails in group version 4 (with the
//! execution time) and parameters with purpose codes and formats; HICDU 2
//! is HICDU 1 again.

use super::details::{StandingOrderDetails, StandingOrderDetailsV4, Suspension};
use crate::types::{Date, SepaDescriptor};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::debit::{family, parameters};
use crate::v3::segment::business::instant::PurposeCodes;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

crate::segment! {
    /// SEPA-Dauerauftrag aussetzen, version 1: Messages C.10.2.3.3.
    ///
    /// The conditions of elements 5 and 6 depend on the bank's parameters
    /// and on whether it assigned an order id: the operation checks them,
    /// the codec cannot.
    pub struct HkcduV1: "HKCDU" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): the schema the order was listed
        /// in.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the order's document as listed.
        document: Bytes [M personal],
        /// Ausführungsdatum (`dat`, C: O if "Anzahl terminierter
        /// Aussetzungen" (BPD) >= 1, N otherwise): when a dated suspension
        /// is entered; absent for the next execution.
        execution_date: Option<Date> [C],
        /// Auftragsidentifikation (`an ..99`, C: M if the bank assigned one,
        /// N otherwise).
        order_id: Option<OrderId> [C],
        /// Dauerauftragdetails (group version 3, M): the order's schedule as
        /// listed.
        details: StandingOrderDetails [M],
        /// Aussetzung (group version 3, M).
        suspension: Suspension [M],
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsaussetzung bestätigen, version 1: Messages
    /// C.10.2.3.3.
    pub struct HicduV1: "HICDU" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
        /// Auftragsidentifikation alt (`an ..99`, O).
        previous_order_id: Option<OrderId> [O],
    }
}

crate::group! {
    /// Parameter SEPA-Dauerauftrag aussetzen, version 1 [Messages D].
    ///
    /// Wire form: `0:1:360:1:J:J`. "Die maximale Vorlaufzeit muss größer
    /// oder gleich der minimalen Vorlaufzeit sein": the codec refuses to
    /// write a group that breaks it.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct SuspendParameters, check = suspend_rules {
        /// Anzahl terminierter Aussetzungen (`num 1`, M): pending dated
        /// suspensions allowed per order; 0 none.
        max_scheduled_suspensions: Num<1> [M],
        /// Minimale Vorlaufzeit (`num ..4`, M): calendar days.
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M): calendar days.
        max_lead_days: Num<4> [M],
        /// Aussetzungseingabe (`code 1`, M: 1 "Aussetzen bis", 2 "Anzahl
        /// Aussetzungen", 3 both): how a suspension may say its end.
        end_input: Num<1> [M range(1..=3)],
        /// Aussetzung jährlich wiederkehrend erlaubt (`jn`, M).
        yearly_allowed: bool [M],
        /// Abweichender Betrag erlaubt (`jn`, M).
        different_amount_allowed: bool [M],
    }
}

parameters! {
    /// SEPA-Dauerauftrag aussetzen Parameter, version 1: Messages
    /// C.10.2.3.3.
    HicdusV1: "HICDUS" version 1, SuspendParameters
}

crate::segment! {
    /// SEPA-Dauerauftrag aussetzen, version 2: \[CR0540\] A.1.1.1.3. The
    /// elements of version 1, with Dauerauftragdetails version 4.
    pub struct HkcduV2: "HKCDU" version 2, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M).
        document: Bytes [M personal],
        /// Ausführungsdatum (`dat`, C), as in version 1.
        execution_date: Option<Date> [C],
        /// Auftragsidentifikation (`an ..99`, C), as in version 1.
        order_id: Option<OrderId> [C],
        /// Dauerauftragdetails (group version 4, M).
        details: StandingOrderDetailsV4 [M],
        /// Aussetzung (group version 3, M).
        suspension: Suspension [M],
    }
}

impl From<HkcduV1> for HkcduV2 {
    fn from(hkcdu: HkcduV1) -> Self {
        Self {
            account: hkcdu.account,
            descriptor: hkcdu.descriptor,
            document: hkcdu.document,
            execution_date: hkcdu.execution_date,
            order_id: hkcdu.order_id,
            details: hkcdu.details.into(),
            suspension: hkcdu.suspension,
        }
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsaussetzung bestätigen, version 2: \[CR0540\]
    /// A.1.1.1.3, the elements of version 1.
    pub struct HicduV2: "HICDU" version 2, Response {
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
        /// Auftragsidentifikation alt (`an ..99`, O).
        previous_order_id: Option<OrderId> [O],
    }
}

crate::group! {
    /// Parameter SEPA-Dauerauftrag aussetzen, version 2 (\[CR0540\] Data
    /// Dictionary): the elements of version 1, then the purpose codes and
    /// the formats the transaction accepts. The lead-time rule of version 1
    /// applies.
    #[derive(Clone, PartialEq, Eq)]
    pub struct SuspendParametersV2, check = suspend_rules_v2 {
        /// Anzahl terminierter Aussetzungen (`num 1`, M).
        max_scheduled_suspensions: Num<1> [M],
        /// Minimale Vorlaufzeit (`num ..4`, M).
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M).
        max_lead_days: Num<4> [M],
        /// Aussetzungseingabe (`code 1`, M: 1, 2, 3).
        end_input: Num<1> [M range(1..=3)],
        /// Aussetzung jährlich wiederkehrend erlaubt (`jn`, M).
        yearly_allowed: bool [M],
        /// Abweichender Betrag erlaubt (`jn`, M).
        different_amount_allowed: bool [M],
        /// Zulässige Purpose codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

impl SuspendParametersV2 {
    /// The elements both versions have, for the rules they share.
    pub fn common(&self) -> SuspendParameters {
        SuspendParameters {
            max_scheduled_suspensions: self.max_scheduled_suspensions,
            min_lead_days: self.min_lead_days,
            max_lead_days: self.max_lead_days,
            end_input: self.end_input,
            yearly_allowed: self.yearly_allowed,
            different_amount_allowed: self.different_amount_allowed,
        }
    }
}

parameters! {
    /// SEPA-Dauerauftrag aussetzen Parameter, version 2: \[CR0540\]
    /// A.1.1.1.3.
    HicdusV2: "HICDUS" version 2, SuspendParametersV2
}

family! {
    /// HKCDU, all implemented versions.
    Hkcdu: "HKCDU" { V1(HkcduV1) = 1, V2(HkcduV2) = 2 }
}

family! {
    /// HICDU, all implemented versions.
    Hicdu: "HICDU" { V1(HicduV1) = 1, V2(HicduV2) = 2 }
}

family! {
    /// HICDUS, all implemented versions.
    Hicdus: "HICDUS" { V1(HicdusV1) = 1, V2(HicdusV2) = 2 }
}

/// [Messages D "Maximale Vorlaufzeit"].
fn suspend_rules(parameters: &SuspendParameters, _: Direction) -> Result<(), Violation> {
    if parameters.max_lead_days < parameters.min_lead_days {
        return Err(Violation::invalid("max_lead_days"));
    }
    Ok(())
}

/// [CR0540 Data Dictionary "Maximale Vorlaufzeit"], as in version 1.
fn suspend_rules_v2(parameters: &SuspendParametersV2, direction: Direction) -> Result<(), Violation> {
    suspend_rules(&parameters.common(), direction)
}
