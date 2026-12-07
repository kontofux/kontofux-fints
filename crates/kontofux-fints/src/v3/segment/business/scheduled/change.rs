//! Terminierte SEPA-Überweisung ändern (HKCSA, HICSA, HICSAS, version 1)
//! [Messages C.10.2.2.2] and löschen (HKCSL, HICSLS, version 1; no data
//! segment answers) [Messages C.10.2.2.4].
//!
//! A change carries the whole transfer as it is to be executed, with the
//! order id the bank gave it; it must use the schema the transfer was
//! listed in. A deletion names the order id and, where the bank's
//! parameters ask for it ("Senden der Auftragsdaten erforderlich"), the
//! listed transfer's descriptor and document.

use super::ScheduledTransferParameters;
use crate::types::SepaDescriptor;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::debit::{family, parameters};
use crate::v3::segment::element::Bytes;
use crate::v3::segment::group::Kti;

crate::segment! {
    /// Terminierte SEPA-Überweisung ändern, version 1: Messages C.10.2.2.2.
    pub struct HkcsaV1: "HKCSA" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): the schema the transfer was
        /// listed in.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the whole transfer as changed,
        /// with its execution date.
        document: Bytes [M personal],
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
    }
}

crate::segment! {
    /// Änderung terminierter SEPA-Überweisung bestätigen, version 1:
    /// Messages C.10.2.2.2. "Falls eine neue Auftragsidentifikation vergeben
    /// wurde, ist der lokale Bestand im Kundenprodukt zu aktualisieren."
    pub struct HicsaV1: "HICSA" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, M): the changed transfer's id.
        order_id: OrderId [M],
        /// Auftragsidentifikation alt (`an ..99`, O): the id before.
        previous_order_id: Option<OrderId> [O],
    }
}

parameters! {
    /// Terminierte SEPA-Überweisung ändern Parameter, version 1: Messages
    /// C.10.2.2.2. The group has the lead times of the submission's.
    HicsasV1: "HICSAS" version 1, ScheduledTransferParameters
}

crate::segment! {
    /// Terminierte SEPA-Überweisung löschen, version 1: Messages
    /// C.10.2.2.4. The conditions of elements 3 and 4 depend on the bank's
    /// parameters: the operation checks them, the codec cannot.
    pub struct HkcslV1: "HKCSL" version 1, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, C: M if "Senden der Auftragsdaten
        /// erforderlich" (BPD) is `J`, O otherwise).
        descriptor: Option<SepaDescriptor> [C],
        /// SEPA pain message (`bin ..`, C: as the descriptor).
        document: Option<Bytes> [C personal],
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
    }
}

crate::group! {
    /// Parameter Löschung terminierter SEPA-Überweisungen, version 1
    /// [Messages D].
    ///
    /// Wire form: `J`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct DeleteScheduledParameters {
        /// Senden der Auftragsdaten erforderlich (`jn`, M): whether the
        /// deletion carries the transfer's descriptor and document.
        order_data_required: bool [M],
    }
}

parameters! {
    /// Terminierte SEPA-Überweisung löschen Parameter, version 1: Messages
    /// C.10.2.2.4.
    HicslsV1: "HICSLS" version 1, DeleteScheduledParameters
}

family! {
    /// HKCSA, all implemented versions.
    Hkcsa: "HKCSA" { V1(HkcsaV1) = 1 }
}

family! {
    /// HICSA, all implemented versions.
    Hicsa: "HICSA" { V1(HicsaV1) = 1 }
}

family! {
    /// HICSAS, all implemented versions.
    Hicsas: "HICSAS" { V1(HicsasV1) = 1 }
}

family! {
    /// HKCSL, all implemented versions.
    Hkcsl: "HKCSL" { V1(HkcslV1) = 1 }
}

family! {
    /// HICSLS, all implemented versions.
    Hicsls: "HICSLS" { V1(HicslsV1) = 1 }
}
