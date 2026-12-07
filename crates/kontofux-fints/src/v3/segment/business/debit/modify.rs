//! Changing a pending single direct debit: Änderung terminierter
//! SEPA-Einzellastschriften (CORE: HKDSA, HIDSA, HIDSAS) [Messages
//! C.10.2.5.4.4] and SEPA-Firmeneinzellastschriften (B2B: HKBSA, HIBSA,
//! HIBSAS) [Messages C.10.2.6.2.3], version 1.
//!
//! "Die Felder sind so zu belegen, wie die terminierte SEPA- …
//! Einzellastschrift nach der Änderung ausgeführt werden soll": the whole
//! new document, with the order id the bank gave. The client fetches the
//! pending debits first and must use "das gleiche pain message-Schema,
//! welches zuvor in der Bestandsabfrage durch das Kreditinstitut geliefert
//! wurde". The bank may give the changed debit a new order id (HIDSA, with
//! the old one); batches cannot be changed, only cancelled and submitted
//! again [Messages C.10.3.2.2].

use super::{SequenceLeadTimes, family, parameters};
use crate::types::SepaDescriptor;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::Bytes;
use crate::v3::segment::group::Kti;

/// Declares the change of a single debit.
macro_rules! change_order {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 1, Request {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// SEPA Descriptor (`an ..256`, M): the schema of the
                /// listing.
                descriptor: SepaDescriptor [M],
                /// SEPA pain message (`bin ..`, M): the debit as it is to be
                /// executed after the change.
                document: Bytes [M personal],
                /// Auftragsidentifikation (`an ..99`, M).
                order_id: OrderId [M],
            }
        }
    };
}

/// Declares the confirmation of a change.
macro_rules! change_confirmation {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 1, Response {
                /// Auftragsidentifikation (`an ..99`, M): the id of the
                /// changed debit.
                order_id: OrderId [M],
                /// Auftragsidentifikation alt (`an ..99`, O): the id before,
                /// where the bank gave a new one ("Falls eine neue
                /// Auftragsidentifikation vergeben wurde, ist der lokale
                /// Bestand im Kundenprodukt zu aktualisieren").
                previous_order_id: Option<OrderId> [O],
            }
        }
    };
}

change_order! {
    /// Terminierte SEPA-Einzellastschrift ändern, version 1: Messages
    /// C.10.2.5.4.4 "Kundenauftrag".
    HkdsaV1: "HKDSA"
}

change_confirmation! {
    /// Änderung terminierter SEPA-Einzellastschrift bestätigen, version 1:
    /// Messages C.10.2.5.4.4 "Kreditinstitutsrückmeldung".
    HidsaV1: "HIDSA"
}

parameters! {
    /// Terminierte SEPA-Einzellastschriften ändern Parameter, version 1:
    /// Messages C.10.2.5.4.4 "Bankparameterdaten" [Messages D "Parameter
    /// terminierte SEPA-Einzellastschrift ändern"].
    HidsasV1: "HIDSAS" version 1, SequenceLeadTimes
}

change_order! {
    /// Terminierte SEPA-Firmeneinzellastschrift ändern, version 1: Messages
    /// C.10.2.6.2.3 "Kundenauftrag".
    HkbsaV1: "HKBSA"
}

change_confirmation! {
    /// Änderung terminierter SEPA-Firmeneinzellastschrift bestätigen,
    /// version 1: Messages C.10.2.6.2.3 "Kreditinstitutsrückmeldung".
    HibsaV1: "HIBSA"
}

parameters! {
    /// Terminierte SEPA-Firmeneinzellastschrift ändern Parameter, version 1:
    /// Messages C.10.2.6.2.3 "Bankparameterdaten".
    HibsasV1: "HIBSAS" version 1, SequenceLeadTimes
}

family! {
    /// HKDSA, all implemented versions.
    Hkdsa: "HKDSA" { V1(HkdsaV1) = 1 }
}

family! {
    /// HIDSA, all implemented versions.
    Hidsa: "HIDSA" { V1(HidsaV1) = 1 }
}

family! {
    /// HIDSAS, all implemented versions.
    Hidsas: "HIDSAS" { V1(HidsasV1) = 1 }
}

family! {
    /// HKBSA, all implemented versions.
    Hkbsa: "HKBSA" { V1(HkbsaV1) = 1 }
}

family! {
    /// HIBSA, all implemented versions.
    Hibsa: "HIBSA" { V1(HibsaV1) = 1 }
}

family! {
    /// HIBSAS, all implemented versions.
    Hibsas: "HIBSAS" { V1(HibsasV1) = 1 }
}
