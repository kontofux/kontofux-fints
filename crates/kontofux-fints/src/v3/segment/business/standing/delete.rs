//! SEPA-Dauerauftragslöschung: HKCDL and HICDLS in versions 1
//! [Messages C.10.2.3.6] and 2 (\[CR0540\] A.1.1.1.6). Version 2 carries
//! Dauerauftragdetails version 4 and parameters with purpose codes and
//! formats; Deutsche Bank offers version 2 only.
//!
//! There is no HICDL: the bank answers with return codes only ("Es werden
//! keine Datensegmente zurückgemeldet"). Unlike a change, a deletion also
//! works without an order id, by sending the order's data, unless the bank
//! forbids that in its parameters.

use super::details::{StandingOrderDetails, StandingOrderDetailsV4};
use crate::types::{Date, SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::instant::PurposeCodes;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter SEPA-Dauerauftrag löschen, group version 1 [Messages D].
    ///
    /// Wire form: `1:360:J:J`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct DeleteParameters {
        /// Minimale Vorlaufzeit (`num ..4`, M): calendar days.
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M): calendar days.
        max_lead_days: Num<4> [M],
        /// Löschung terminierbar (`jn`, M): whether a deletion may name the
        /// date from which the order no longer runs; otherwise it takes effect
        /// at once.
        scheduled_deletion: bool [M],
        /// Senden der Auftragsdaten erforderlich (`jn`, M): whether HKCDL must
        /// carry the order's descriptor and document.
        order_data_required: bool [M],
    }
}

crate::segment! {
    /// SEPA-Dauerauftrag löschen, version 1: Messages C.10.2.3.6. The data
    /// sent are those of the order as listed, for the bank's plausibility
    /// checks.
    ///
    /// The conditions of elements 3 to 6 depend on the bank's parameters
    /// and on whether it assigned an order id: the operation checks them,
    /// the codec cannot.
    pub struct HkcdlV1: "HKCDL" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, C: M if "Senden der Auftragsdaten
        /// erforderlich" (BPD) is `J`, O otherwise): the schema the order
        /// was listed in.
        descriptor: Option<SepaDescriptor> [C],
        /// SEPA pain message (`bin ..`, C: as the descriptor).
        document: Option<Bytes> [C personal],
        /// Ausführungsdatum (`dat`, C: O if "Löschung terminierbar" (BPD) is
        /// `J`, N otherwise): the first date the order no longer runs, one
        /// on which it would run; absent for at once.
        execution_date: Option<Date> [C],
        /// Auftragsidentifikation (`an ..99`, C: M if the bank assigned
        /// one, N otherwise).
        order_id: Option<OrderId> [C],
        /// Dauerauftragdetails (group version 3, M).
        details: StandingOrderDetails [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Dauerauftrag löschen Parameter, version 1: Messages C.10.2.3.6.
    HicdlsV1: "HICDLS" version 1, DeleteParameters
}

crate::group! {
    /// Parameter SEPA-Dauerauftrag löschen, group version 2 (\[CR0540\]
    /// Data Dictionary): version 1 with purpose codes and formats.
    #[derive(Clone, PartialEq, Eq)]
    pub struct DeleteParametersV2 {
        /// Minimale Vorlaufzeit (`num ..4`, M): calendar days.
        min_lead_days: Num<4> [M],
        /// Maximale Vorlaufzeit (`num ..4`, M): calendar days.
        max_lead_days: Num<4> [M],
        /// Löschung terminierbar (`jn`, M).
        scheduled_deletion: bool [M],
        /// Senden der Auftragsdaten erforderlich (`jn`, M).
        order_data_required: bool [M],
        /// Zulässige Purpose codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

impl DeleteParametersV2 {
    /// The elements version 1 has, which decide what the request carries.
    pub fn common(&self) -> DeleteParameters {
        DeleteParameters {
            min_lead_days: self.min_lead_days,
            max_lead_days: self.max_lead_days,
            scheduled_deletion: self.scheduled_deletion,
            order_data_required: self.order_data_required,
        }
    }
}

crate::segment! {
    /// SEPA-Dauerauftrag löschen, version 2: \[CR0540\] A.1.1.1.6. Version 1
    /// with Dauerauftragdetails version 4.
    pub struct HkcdlV2: "HKCDL" version 2, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, C: M if "Senden der Auftragsdaten
        /// erforderlich" (BPD) is `J`, O otherwise).
        descriptor: Option<SepaDescriptor> [C],
        /// SEPA pain message (`bin ..`, C: as the descriptor).
        document: Option<Bytes> [C personal],
        /// Ausführungsdatum (`dat`, C: O if "Löschung terminierbar" (BPD) is
        /// `J`, N otherwise).
        execution_date: Option<Date> [C],
        /// Auftragsidentifikation (`an ..99`, C: M if the bank assigned
        /// one, N otherwise).
        order_id: Option<OrderId> [C],
        /// Dauerauftragdetails (group version 4, M).
        details: StandingOrderDetailsV4 [M],
    }
}

impl From<HkcdlV1> for HkcdlV2 {
    /// The same deletion in the newer version.
    fn from(hkcdl: HkcdlV1) -> Self {
        Self {
            account: hkcdl.account,
            descriptor: hkcdl.descriptor,
            document: hkcdl.document,
            execution_date: hkcdl.execution_date,
            order_id: hkcdl.order_id,
            details: hkcdl.details.into(),
        }
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Dauerauftrag löschen Parameter, version 2: \[CR0540\] A.1.1.1.6.
    HicdlsV2: "HICDLS" version 2, DeleteParametersV2
}

/// HKCDL, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkcdl {
    /// Version 1.
    V1(HkcdlV1),
    /// Version 2.
    V2(HkcdlV2),
}

impl Family for Hkcdl {
    const ID: SegmentId = SegmentId::from_static("HKCDL");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HICDLS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicdls {
    /// Version 1.
    V1(HicdlsV1),
    /// Version 2.
    V2(HicdlsV2),
}

impl Family for Hicdls {
    const ID: SegmentId = SegmentId::from_static("HICDLS");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}
