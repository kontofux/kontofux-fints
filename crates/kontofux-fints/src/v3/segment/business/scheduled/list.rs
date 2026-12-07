//! Bestand terminierter SEPA-Überweisungen abrufen: HKCSB, HICSB and HICSBS
//! in versions 1 and 2 [Messages C.10.2.2.3.1, C.10.2.2.3.2].
//!
//! One HICSB per pending scheduled transfer, with its document; the bank may
//! cut the list into pages with a touchdown point [Formals B.6.3]. As in the
//! lists of pending direct debits, two request elements depend on the BPD:
//! "Von Datum"/"Bis Datum" (O if "Zeitraum möglich" = J, N otherwise) and
//! "Maximale Anzahl Einträge" (O if "Eingabe Anzahl Einträge erlaubt" = J,
//! N otherwise; `> 0`). Version 2 of HICSB replaces "Auftrag löschbar" by
//! the "SEPA-C-Code" and adds the "Status SEPA-Auftrag"; version 2 of the
//! parameters adds the schemas of the transaction.

use crate::types::{Date, SepaDescriptor, Touchdown};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::debit::{family, parameters};
use crate::v3::segment::business::instant::{CancellationCode, SepaOrderStatus};
use crate::v3::segment::business::standing::SupportedPainMessages;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Kti;

/// Declares the list request in one version: both versions have the same
/// elements [Messages C.10.2.2.3.1, C.10.2.2.3.2].
macro_rules! list_request {
    ($(#[$meta:meta])* $name:ident: version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: "HKCSB" version $version, Request {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// Unterstützte SEPA pain messages (M): the pain.001 schemas
                /// the client reads.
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

list_request! {
    /// Bestand terminierter SEPA-Überweisungen anfordern, version 1:
    /// Messages C.10.2.2.3.1.
    HkcsbV1: version 1
}

list_request! {
    /// Bestand terminierter SEPA-Überweisungen anfordern, version 2:
    /// Messages C.10.2.2.3.2.
    HkcsbV2: version 2
}

crate::segment! {
    /// Bestand terminierter SEPA-Überweisungen rückmelden, version 1:
    /// Messages C.10.2.2.3.1. One segment per pending transfer.
    pub struct HicsbV1: "HICSB" version 1, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pending transfer.
        document: Bytes [M personal],
        /// Auftragsidentifikation (`an ..99`, C: M if the bank gave one).
        order_id: Option<OrderId> [C],
        /// Auftrag löschbar (`jn`, O).
        deletable: Option<bool> [O],
        /// Auftrag änderbar (`jn`, O).
        changeable: Option<bool> [O],
    }
}

crate::segment! {
    /// Bestand terminierter SEPA-Überweisungen rückmelden, version 2:
    /// Messages C.10.2.2.3.2. One segment per pending transfer.
    pub struct HicsbV2: "HICSB" version 2, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pending transfer.
        document: Bytes [M personal],
        /// Auftragsidentifikation (`an ..99`, C: M if the bank gave one).
        order_id: Option<OrderId> [C],
        /// SEPA-C-Code (`code`, O: 1, 2, 3).
        cancellation: Option<CancellationCode> [O],
        /// Auftrag änderbar (`jn`, O).
        changeable: Option<bool> [O],
        /// Status SEPA-Auftrag (`code`, O: 1 to 5).
        status: Option<SepaOrderStatus> [O],
    }
}

crate::group! {
    /// Parameter Bestand terminierter SEPA-Überweisungen, version 1
    /// [Messages D].
    ///
    /// Wire form: `J:N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ScheduledListParametersV1 {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Zeitraum möglich (`jn`, M).
        period_allowed: bool [M],
    }
}

crate::group! {
    /// Parameter Bestand terminierter SEPA-Überweisungen, version 2
    /// [Messages D]: as version 1, and the schemas of the transaction.
    #[derive(Clone, PartialEq, Eq)]
    pub struct ScheduledListParametersV2 {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Zeitraum möglich (`jn`, M).
        period_allowed: bool [M],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

parameters! {
    /// Bestand terminierter SEPA-Überweisungen Parameter, version 1:
    /// Messages C.10.2.2.3.1.
    HicsbsV1: "HICSBS" version 1, ScheduledListParametersV1
}

parameters! {
    /// Bestand terminierter SEPA-Überweisungen Parameter, version 2:
    /// Messages C.10.2.2.3.2.
    HicsbsV2: "HICSBS" version 2, ScheduledListParametersV2
}

family! {
    /// HKCSB, all implemented versions.
    Hkcsb: "HKCSB" { V1(HkcsbV1) = 1, V2(HkcsbV2) = 2 }
}

family! {
    /// HICSB, all implemented versions.
    Hicsb: "HICSB" { V1(HicsbV1) = 1, V2(HicsbV2) = 2 }
}

family! {
    /// HICSBS, all implemented versions.
    Hicsbs: "HICSBS" { V1(HicsbsV1) = 1, V2(HicsbsV2) = 2 }
}
