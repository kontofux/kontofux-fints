//! SEPA-Dauerauftragsbestand abrufen: HKCDB, HICDB and HICDBS in versions 1
//! [Messages C.10.2.3.4] and 2 (\[CR0540\] A.1.1.1.4).
//!
//! Version 2 came with the instant standing orders: its HICDB carries
//! Dauerauftragdetails version 4 (with an execution time), its parameters
//! the permitted purpose codes and the supported SEPA formats. Deutsche
//! Bank offers version 2 only.
//!
//! The bank answers with one HICDB per order, each as the order would run
//! at its next execution, and may cut the list into pages with a touchdown
//! point [Formals B.6.3].

use super::details::{StandingOrderDetails, StandingOrderDetailsV4, Suspension};
use crate::types::{SegmentId, SepaDescriptor, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::instant::PurposeCodes;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Unterstützte SEPA pain messages, group version 1 [Messages D]: 1 to 99
    /// SEPA descriptors, each the URN of a schema the client can read; chosen
    /// from those the bank lists in HISPAS.
    ///
    /// Wire form: `urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09` (the
    /// colons of a URN are escaped [Formals H.1.3]).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SupportedPainMessages(pub Vec<SepaDescriptor>) [M];
}

crate::group! {
    /// Parameter SEPA-Dauerauftragsbestand, group version 1 [Messages D].
    ///
    /// Wire form: `J`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ListParameters {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKCDB may limit
        /// the number of orders per answer.
        max_entries_allowed: bool [M],
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsbestand anfordern, version 1: Messages C.10.2.3.4.
    pub struct HkcdbV1: "HKCDB" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Unterstützte SEPA pain messages (M): the schemas the client
        /// reads.
        formats: SupportedPainMessages [M],
        /// Auftragsidentifikation (`an ..99`, O): only this order; all
        /// orders of the account if absent.
        order_id: Option<OrderId> [O],
        /// Maximale Anzahl Einträge (`num ..4`, C: > 0; O if "Eingabe
        /// Anzahl Einträge erlaubt" (BPD) is `J`, N otherwise).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C: M if the bank returned one, N
        /// otherwise).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsbestand rückmelden, version 1: Messages
    /// C.10.2.3.4. One segment per order.
    pub struct HicdbV1: "HICDB" version 1, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the order as its next execution
        /// would be.
        document: Bytes [M personal],
        /// Auftragsidentifikation (`an ..99`, O): without it the order can
        /// only be deleted by its data.
        order_id: Option<OrderId> [O],
        /// Dauerauftragdetails (group version 3, M).
        details: StandingOrderDetails [M],
        /// Aussetzung (group version 3, O).
        suspension: Option<Suspension> [O personal],
        /// Auftrag änderbar (`jn`, O): absent means `N` [Formals B.4.2].
        changeable: Option<bool> [O],
        /// Auftrag aussetzbar (`jn`, O): absent means `N`.
        suspendable: Option<bool> [O],
        /// Auftrag löschbar (`jn`, O): absent means `N`.
        deletable: Option<bool> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Dauerauftragsbestand Parameter, version 1: Messages C.10.2.3.4.
    HicdbsV1: "HICDBS" version 1, ListParameters
}

crate::group! {
    /// Parameter SEPA-Dauerauftragsbestand, group version 2 (\[CR0540\]
    /// Data Dictionary).
    ///
    /// Wire form: `N:;:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct ListParametersV2 {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Zulässige Purpose codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsbestand anfordern, version 2: \[CR0540\]
    /// A.1.1.1.4. The elements of version 1.
    pub struct HkcdbV2: "HKCDB" version 2, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Unterstützte SEPA pain messages (M).
        formats: SupportedPainMessages [M],
        /// Auftragsidentifikation (`an ..99`, O).
        order_id: Option<OrderId> [O],
        /// Maximale Anzahl Einträge (`num ..4`, C: > 0).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C).
        touchdown: Option<Touchdown> [C],
    }
}

impl From<HkcdbV1> for HkcdbV2 {
    /// The same elements in the newer version.
    fn from(hkcdb: HkcdbV1) -> Self {
        Self {
            account: hkcdb.account,
            formats: hkcdb.formats,
            order_id: hkcdb.order_id,
            max_entries: hkcdb.max_entries,
            touchdown: hkcdb.touchdown,
        }
    }
}

crate::segment! {
    /// SEPA-Dauerauftragsbestand rückmelden, version 2: \[CR0540\]
    /// A.1.1.1.4. One segment per order.
    pub struct HicdbV2: "HICDB" version 2, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M).
        document: Bytes [M personal],
        /// Auftragsidentifikation (`an ..99`, O).
        order_id: Option<OrderId> [O],
        /// Dauerauftragdetails (group version 4, M).
        details: StandingOrderDetailsV4 [M],
        /// Aussetzung (group version 3, O).
        suspension: Option<Suspension> [O personal],
        /// Auftrag änderbar (`jn`, O): absent means `N`.
        changeable: Option<bool> [O],
        /// Auftrag aussetzbar (`jn`, O): absent means `N`.
        suspendable: Option<bool> [O],
        /// Auftrag löschbar (`jn`, O): absent means `N`.
        deletable: Option<bool> [O],
    }
}

impl From<HicdbV2> for HicdbV1 {
    /// The order as version 1 lists it: without the execution time, which
    /// only instant standing orders have.
    fn from(hicdb: HicdbV2) -> Self {
        Self {
            account: hicdb.account,
            descriptor: hicdb.descriptor,
            document: hicdb.document,
            order_id: hicdb.order_id,
            details: hicdb.details.without_time(),
            suspension: hicdb.suspension,
            changeable: hicdb.changeable,
            suspendable: hicdb.suspendable,
            deletable: hicdb.deletable,
        }
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Dauerauftragsbestand Parameter, version 2: \[CR0540\] A.1.1.1.4.
    HicdbsV2: "HICDBS" version 2, ListParametersV2
}

/// HKCDB, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkcdb {
    /// Version 1.
    V1(HkcdbV1),
    /// Version 2.
    V2(HkcdbV2),
}

impl Family for Hkcdb {
    const ID: SegmentId = SegmentId::from_static("HKCDB");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HICDB, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicdb {
    /// Version 1.
    V1(HicdbV1),
    /// Version 2.
    V2(HicdbV2),
}

impl Family for Hicdb {
    const ID: SegmentId = SegmentId::from_static("HICDB");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HICDBS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hicdbs {
    /// Version 1.
    V1(HicdbsV1),
    /// Version 2.
    V2(HicdbsV2),
}

impl Family for Hicdbs {
    const ID: SegmentId = SegmentId::from_static("HICDBS");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}
