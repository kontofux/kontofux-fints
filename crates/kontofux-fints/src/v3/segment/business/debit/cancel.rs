//! Cancelling a pending direct debit: Löschung terminierter
//! SEPA-Einzellastschriften (CORE: HKDSL, HIDSLS) [Messages C.10.2.5.4.7],
//! SEPA-Firmeneinzellastschrift (B2B: HKBSL, HIBSLS) [Messages C.10.2.6.2.6],
//! SEPA-Sammellastschriften (CORE: HKDML, HIDMLS) [Messages C.10.3.2.2.5]
//! and SEPA-Firmensammellastschriften (B2B: HKBML, HIBMLS) [Messages
//! C.10.3.3.2.4], all version 1.
//!
//! A pending debit is named by its order id; "Es können jedoch nur Aufträge
//! gelöscht werden, die auch im Bestand aufgeführt werden", and there is no
//! minimum lead time. A single debit is sent with its document where the
//! bank asks for it ("Senden der Auftragsdaten erforderlich", then "zwingend
//! das gleiche pain message-Schema …, welches zuvor in der Bestandsabfrage
//! durch das Kreditinstitut geliefert wurde"); a batch always with the data
//! of its listing (account, dates, count, sum) "um kreditinstitutsseitige
//! Plausibilitätsprüfungen zu ermöglichen". No data segment answers: 0010
//! ("Auftrag zur Löschung vorgemerkt"), 0020 ("Auftrag gelöscht") or 9210
//! ("Auftrag existiert nicht bzw. wurde bereits ausgeführt") say it.

use super::{family, parameters};
use crate::types::{Date, SepaDescriptor};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kti};

/// Declares the cancellation of a single debit.
macro_rules! cancel_single {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 1, Request, check = descriptor_with_document {
                /// Kontoverbindung international (`kti`, M).
                account: Kti [M personal],
                /// SEPA Descriptor (`an ..256`, C: M if "Senden der
                /// Auftragsdaten erforderlich" = J, O otherwise).
                descriptor: Option<SepaDescriptor> [C],
                /// SEPA pain message (`bin ..`, C: as the descriptor): the
                /// debit as the bank listed it.
                document: Option<Bytes> [C personal],
                /// Auftragsidentifikation (`an ..99`, M).
                order_id: OrderId [M],
            }
        }
    };
}

/// Declares the cancellation of a batch.
macro_rules! cancel_batch {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version 1, Request {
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

/// Declares the parameters of a batch cancellation: "Geschäftsvorfall-
/// spezifische Parameter existieren nicht".
macro_rules! cancel_batch_parameters {
    ($(#[$meta:meta])* $name:ident: $id:literal) => {
        crate::v3::segment::parameters::parameter_segment! {
            $(#[$meta])*
            $name: $id version 1
        }
    };
}

crate::group! {
    /// Parameter Löschung terminierter SEPA-Einzellastschrift and
    /// SEPA-Firmeneinzellastschrift, version 1 [Messages D].
    ///
    /// Wire form: `J`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct CancelDebitParameters {
        /// Senden der Auftragsdaten erforderlich (`jn`, M): whether the
        /// cancellation carries the debit's descriptor and document.
        order_data_required: bool [M],
    }
}

cancel_single! {
    /// Terminierte SEPA-Einzellastschrift löschen, version 1: Messages
    /// C.10.2.5.4.7.
    HkdslV1: "HKDSL"
}

parameters! {
    /// Terminierte SEPA-Einzellastschrift löschen Parameter, version 1:
    /// Messages C.10.2.5.4.7.
    HidslsV1: "HIDSLS" version 1, CancelDebitParameters
}

cancel_single! {
    /// Terminierte SEPA-Firmeneinzellastschrift löschen, version 1: Messages
    /// C.10.2.6.2.6.
    HkbslV1: "HKBSL"
}

parameters! {
    /// Terminierte SEPA-Firmeneinzellastschrift löschen Parameter, version
    /// 1: Messages C.10.2.6.2.6.
    HibslsV1: "HIBSLS" version 1, CancelDebitParameters
}

cancel_batch! {
    /// Terminierte SEPA-Sammellastschrift löschen, version 1: Messages
    /// C.10.3.2.2.5.
    HkdmlV1: "HKDML"
}

cancel_batch_parameters! {
    /// Terminierte SEPA-Sammellastschrift löschen Parameter, version 1:
    /// Messages C.10.3.2.2.5; only the elements of Formals D.6.
    HidmlsV1: "HIDMLS"
}

cancel_batch! {
    /// Terminierte SEPA-Firmensammellastschrift löschen, version 1: Messages
    /// C.10.3.3.2.4.
    HkbmlV1: "HKBML"
}

cancel_batch_parameters! {
    /// Terminierte SEPA-Firmensammellastschrift löschen Parameter, version
    /// 1: Messages C.10.3.3.2.4; only the elements of Formals D.6.
    HibmlsV1: "HIBMLS"
}

family! {
    /// HKDSL, all implemented versions.
    Hkdsl: "HKDSL" { V1(HkdslV1) = 1 }
}

family! {
    /// HIDSLS, all implemented versions.
    Hidsls: "HIDSLS" { V1(HidslsV1) = 1 }
}

family! {
    /// HKBSL, all implemented versions.
    Hkbsl: "HKBSL" { V1(HkbslV1) = 1 }
}

family! {
    /// HIBSLS, all implemented versions.
    Hibsls: "HIBSLS" { V1(HibslsV1) = 1 }
}

family! {
    /// HKDML, all implemented versions.
    Hkdml: "HKDML" { V1(HkdmlV1) = 1 }
}

family! {
    /// HIDMLS, all implemented versions.
    Hidmls: "HIDMLS" { V1(HidmlsV1) = 1 }
}

family! {
    /// HKBML, all implemented versions.
    Hkbml: "HKBML" { V1(HkbmlV1) = 1 }
}

family! {
    /// HIBMLS, all implemented versions.
    Hibmls: "HIBMLS" { V1(HibmlsV1) = 1 }
}

/// What a single cancellation carries of its debit.
trait OrderData {
    fn has_descriptor(&self) -> bool;
    fn has_document(&self) -> bool;
}

impl OrderData for HkdslV1 {
    fn has_descriptor(&self) -> bool {
        self.descriptor.is_some()
    }
    fn has_document(&self) -> bool {
        self.document.is_some()
    }
}

impl OrderData for HkbslV1 {
    fn has_descriptor(&self) -> bool {
        self.descriptor.is_some()
    }
    fn has_document(&self) -> bool {
        self.document.is_some()
    }
}

/// [Messages C.10.2.5.4.7] descriptor and document share their condition
/// ("Senden der Auftragsdaten erforderlich"): both or neither; a document
/// cannot be read without its schema.
fn descriptor_with_document<S: OrderData>(segment: &S, _: Direction) -> Result<(), Violation> {
    match (segment.has_descriptor(), segment.has_document()) {
        (true, false) => Err(Violation::missing("document")),
        (false, true) => Err(Violation::missing("descriptor")),
        _ => Ok(()),
    }
}
