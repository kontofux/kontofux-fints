//! Listing the pending direct debits of an account: Bestand terminierter
//! SEPA-Einzellastschriften abrufen (CORE: HKDBS, HIDBS, HIDBSS, versions 1
//! and 2) [Messages C.10.2.5.4.5, C.10.2.5.4.6], of
//! SEPA-Firmeneinzellastschriften (B2B: HKBBS, HIBBS, HIBBSS, versions 1 and
//! 2) [Messages C.10.2.6.2.4, C.10.2.6.2.5], and of the batches (CORE:
//! HKDMB, HIDMB, HIDMBS; B2B: HKBMB, HIBMB, HIBMBS; version 1) [Messages
//! C.10.3.2.2.4, C.10.3.3.2.3].
//!
//! Single debits are listed with their document, one segment per debit;
//! batches only by their totals ("Aufgrund des Datenvolumens ist der Abruf
//! der Einzelaufträge nicht möglich"). The bank may cut the list into pages
//! with a touchdown point [Formals B.6.3]. Two elements of each request
//! depend on the BPD:
//!
//! | Element | Condition |
//! |---|---|
//! | Von Datum, Bis Datum | O if "Zeitraum möglich" = J, N otherwise |
//! | Maximale Anzahl Einträge | O if "Eingabe Anzahl Einträge erlaubt" = J, N otherwise; `> 0` |
//!
//! Version 2 of the single lists replaces "Auftrag löschbar" by the
//! "SEPA-C-Code" (how the execution can still be prevented) and adds the
//! "Status SEPA-Auftrag", both in their element version 1: C-codes 1 to 3,
//! states 1 to 5 [Messages D "SEPA-C-Code", "Status SEPA-Auftrag"].

use super::{family, parameters};
use crate::types::{Date, SepaDescriptor, Touchdown};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::instant::{CancellationCode, SepaOrderStatus};
use crate::v3::segment::business::standing::SupportedPainMessages;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kti};

/// Declares the list request of single debits in one version.
macro_rules! single_list_request {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// Unterstützte SEPA pain messages (M): the pain.008 schemas
                /// the client reads, from those of the BPD.
                formats: SupportedPainMessages [M],
                /// Von Datum (`dat`, C: O if "Zeitraum möglich" = J).
                from: Option<Date> [C],
                /// Bis Datum (`dat`, C: O if "Zeitraum möglich" = J).
                until: Option<Date> [C],
                /// Maximale Anzahl Einträge (`num ..4`, C: > 0, O if
                /// "Eingabe Anzahl Einträge erlaubt" = J).
                max_entries: Option<Num<4>> [C nonzero],
                /// Aufsetzpunkt (`an ..35`, C: M if the bank returned one).
                touchdown: Option<Touchdown> [C],
            }
        }
    };
}

/// Declares the list request of batches.
macro_rules! batch_list_request {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// Von Datum (`dat`, C: O if "Zeitraum möglich" = J).
                from: Option<Date> [C],
                /// Bis Datum (`dat`, C: O if "Zeitraum möglich" = J).
                until: Option<Date> [C],
                /// Maximale Anzahl Einträge (`num ..4`, C: > 0).
                max_entries: Option<Num<4>> [C nonzero],
                /// Aufsetzpunkt (`an ..35`, C).
                touchdown: Option<Touchdown> [C],
            }
        }
    };
}

/// Declares a listed single debit in version 1.
macro_rules! listed_v1 {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 1, Response {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// SEPA Descriptor (`an ..256`, M).
                descriptor: SepaDescriptor [M],
                /// SEPA pain message (`bin ..`, M): the pending debit.
                document: Bytes [M personal],
                /// Auftragsidentifikation (`an ..99`, C: M if the bank gave
                /// one).
                order_id: Option<OrderId> [C],
                /// Auftrag löschbar (`jn`, O).
                deletable: Option<bool> [O],
                /// Auftrag änderbar (`jn`, O).
                changeable: Option<bool> [O],
            }
        }
    };
}

/// Declares a listed single debit in version 2.
macro_rules! listed_v2 {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 2, Response, check = element_version_1 {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// SEPA Descriptor (`an ..256`, M).
                descriptor: SepaDescriptor [M],
                /// SEPA pain message (`bin ..`, M): the pending debit.
                document: Bytes [M personal],
                /// Auftragsidentifikation (`an ..99`, C: M if the bank gave
                /// one).
                order_id: Option<OrderId> [C],
                /// SEPA-C-Code (`code`, O: 1, 2, 3).
                cancellation: Option<CancellationCode> [O],
                /// Auftrag änderbar (`jn`, O).
                changeable: Option<bool> [O],
                /// Status SEPA-Auftrag (`code`, O: 1 to 5).
                status: Option<SepaOrderStatus> [O],
            }
        }
    };
}

/// Declares a listed batch.
macro_rules! listed_batch {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 1, Response {
                /// Auftragsidentifikation (`an ..99`, M).
                order_id: OrderId [M],
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// Einreichungsdatum (`dat`, M).
                submitted: Date [M],
                /// Ausführungsdatum (`dat`, M): `<ReqdColltnDt>`.
                collection: Date [M],
                /// Anzahl der Aufträge (`num ..6`, M): `<NbOfTxs>`.
                count: Num<6> [M],
                /// Summe der Beträge (`btg`, M): `<CtrlSum>`.
                total: Btg [M],
            }
        }
    };
}

crate::group! {
    /// Parameter Bestand terminierter SEPA-(Firmen-)Einzellastschriften and
    /// -Sammellastschriften, version 1 [Messages D].
    ///
    /// Wire form: `J:N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct DebitListParametersV1 {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Zeitraum möglich (`jn`, M).
        period_allowed: bool [M],
    }
}

crate::group! {
    /// Parameter Bestand terminierter SEPA-(Firmen-)Einzellastschriften,
    /// version 2 [Messages D]: as version 1, and the schemas of the
    /// transaction.
    ///
    /// Wire form: `J:N:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.008.001.08`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct DebitListParametersV2 {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Zeitraum möglich (`jn`, M).
        period_allowed: bool [M],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

single_list_request! {
    /// Bestand terminierter SEPA-Einzellastschriften anfordern, version 1:
    /// Messages C.10.2.5.4.5.
    HkdbsV1: "HKDBS" version 1
}

single_list_request! {
    /// Bestand terminierter SEPA-Einzellastschriften anfordern, version 2:
    /// Messages C.10.2.5.4.6.
    HkdbsV2: "HKDBS" version 2
}

listed_v1! {
    /// Bestand terminierter SEPA-Einzellastschriften rückmelden, version 1:
    /// Messages C.10.2.5.4.5. One segment per pending debit.
    HidbsV1: "HIDBS"
}

listed_v2! {
    /// Bestand terminierter SEPA-Einzellastschriften rückmelden, version 2:
    /// Messages C.10.2.5.4.6. One segment per pending debit.
    HidbsV2: "HIDBS"
}

parameters! {
    /// Bestand terminierter SEPA-Einzellastschriften Parameter, version 1:
    /// Messages C.10.2.5.4.5.
    HidbssV1: "HIDBSS" version 1, DebitListParametersV1
}

parameters! {
    /// Bestand terminierter SEPA-Einzellastschriften Parameter, version 2:
    /// Messages C.10.2.5.4.6.
    HidbssV2: "HIDBSS" version 2, DebitListParametersV2
}

single_list_request! {
    /// Bestand terminierter SEPA-Firmeneinzellastschriften anfordern,
    /// version 1: Messages C.10.2.6.2.4.
    HkbbsV1: "HKBBS" version 1
}

single_list_request! {
    /// Bestand terminierter SEPA-Firmeneinzellastschriften anfordern,
    /// version 2: Messages C.10.2.6.2.5.
    HkbbsV2: "HKBBS" version 2
}

listed_v1! {
    /// Bestand terminierter SEPA-Firmeneinzellastschriften rückmelden,
    /// version 1: Messages C.10.2.6.2.4.
    HibbsV1: "HIBBS"
}

listed_v2! {
    /// Bestand terminierter SEPA-Firmeneinzellastschriften rückmelden,
    /// version 2: Messages C.10.2.6.2.5.
    HibbsV2: "HIBBS"
}

parameters! {
    /// Bestand terminierter SEPA-Firmeneinzellastschriften Parameter,
    /// version 1: Messages C.10.2.6.2.4.
    HibbssV1: "HIBBSS" version 1, DebitListParametersV1
}

parameters! {
    /// Bestand terminierter SEPA-Firmeneinzellastschriften Parameter,
    /// version 2: Messages C.10.2.6.2.5.
    HibbssV2: "HIBBSS" version 2, DebitListParametersV2
}

batch_list_request! {
    /// Bestand terminierter SEPA-Sammellastschriften anfordern, version 1:
    /// Messages C.10.3.2.2.4.
    HkdmbV1: "HKDMB" version 1
}

listed_batch! {
    /// Bestand terminierter SEPA-Sammellastschriften rückmelden, version 1:
    /// Messages C.10.3.2.2.4. One segment per pending batch.
    HidmbV1: "HIDMB"
}

parameters! {
    /// Bestand terminierter SEPA-Sammellastschriften Parameter, version 1:
    /// Messages C.10.3.2.2.4.
    HidmbsV1: "HIDMBS" version 1, DebitListParametersV1
}

batch_list_request! {
    /// Bestand terminierter SEPA-Firmensammellastschriften anfordern,
    /// version 1: Messages C.10.3.3.2.3.
    HkbmbV1: "HKBMB" version 1
}

listed_batch! {
    /// Bestand terminierter SEPA-Firmensammellastschriften rückmelden,
    /// version 1: Messages C.10.3.3.2.3.
    HibmbV1: "HIBMB"
}

parameters! {
    /// Bestand terminierter SEPA-Firmensammellastschriften Parameter,
    /// version 1: Messages C.10.3.3.2.3.
    HibmbsV1: "HIBMBS" version 1, DebitListParametersV1
}

family! {
    /// HKDBS, all implemented versions.
    Hkdbs: "HKDBS" { V1(HkdbsV1) = 1, V2(HkdbsV2) = 2 }
}

family! {
    /// HIDBS, all implemented versions.
    Hidbs: "HIDBS" { V1(HidbsV1) = 1, V2(HidbsV2) = 2 }
}

family! {
    /// HIDBSS, all implemented versions.
    Hidbss: "HIDBSS" { V1(HidbssV1) = 1, V2(HidbssV2) = 2 }
}

family! {
    /// HKBBS, all implemented versions.
    Hkbbs: "HKBBS" { V1(HkbbsV1) = 1, V2(HkbbsV2) = 2 }
}

family! {
    /// HIBBS, all implemented versions.
    Hibbs: "HIBBS" { V1(HibbsV1) = 1, V2(HibbsV2) = 2 }
}

family! {
    /// HIBBSS, all implemented versions.
    Hibbss: "HIBBSS" { V1(HibbssV1) = 1, V2(HibbssV2) = 2 }
}

family! {
    /// HKDMB, all implemented versions.
    Hkdmb: "HKDMB" { V1(HkdmbV1) = 1 }
}

family! {
    /// HIDMB, all implemented versions.
    Hidmb: "HIDMB" { V1(HidmbV1) = 1 }
}

family! {
    /// HIDMBS, all implemented versions.
    Hidmbs: "HIDMBS" { V1(HidmbsV1) = 1 }
}

family! {
    /// HKBMB, all implemented versions.
    Hkbmb: "HKBMB" { V1(HkbmbV1) = 1 }
}

family! {
    /// HIBMB, all implemented versions.
    Hibmb: "HIBMB" { V1(HibmbV1) = 1 }
}

family! {
    /// HIBMBS, all implemented versions.
    Hibmbs: "HIBMBS" { V1(HibmbsV1) = 1 }
}

/// The values of the element version 1 of "SEPA-C-Code" (1, 2, 3) and
/// "Status SEPA-Auftrag" (1 to 5) [Messages D], which HIDBS and HIBBS
/// version 2 use; the codes beyond belong to version 2 of the elements.
trait ElementVersion1 {
    fn cancellation(&self) -> Option<CancellationCode>;
    fn status(&self) -> Option<SepaOrderStatus>;
}

impl ElementVersion1 for HidbsV2 {
    fn cancellation(&self) -> Option<CancellationCode> {
        self.cancellation
    }
    fn status(&self) -> Option<SepaOrderStatus> {
        self.status
    }
}

impl ElementVersion1 for HibbsV2 {
    fn cancellation(&self) -> Option<CancellationCode> {
        self.cancellation
    }
    fn status(&self) -> Option<SepaOrderStatus> {
        self.status
    }
}

/// [Messages C.10.2.5.4.6, C.10.2.6.2.5] "SEPA-C-Code … 1, 2, 3", "Status
/// SEPA-Auftrag … 1, 2, 3, 4, 5".
fn element_version_1<S: ElementVersion1>(segment: &S, _: Direction) -> Result<(), Violation> {
    if matches!(segment.cancellation(), Some(CancellationCode::Recall)) {
        return Err(Violation::invalid("cancellation"));
    }
    let first_five = [
        SepaOrderStatus::Scheduled,
        SepaOrderStatus::RejectedByFirstAgent,
        SepaOrderStatus::InProgress,
        SepaOrderStatus::ProcessedByCreditor,
        SepaOrderStatus::RTransaction,
    ];
    match segment.status() {
        Some(status) if !first_five.contains(&status) => Err(Violation::invalid("status")),
        _ => Ok(()),
    }
}
