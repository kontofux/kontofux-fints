//! Submitting a batch of direct debits: Terminierte SEPA-Sammellastschrift
//! einreichen (CORE: HKDME, HIDME, HIDMES) [Messages C.10.3.2.2.1,
//! C.10.3.2.2.2] and Terminierte SEPA-Firmensammellastschrift einreichen
//! (B2B: HKBME, HIBME, HIBMES) [Messages C.10.3.3.2.1, C.10.3.3.2.2], each
//! in versions 1 and 2.
//!
//! As the batch transfer ([`batch`](super::super::batch)), with the same two
//! elements that depend on the BPD, checked by the operation:
//!
//! | Element | Condition |
//! |---|---|
//! | Summenfeld | M if "Summenfeld benötigt" = J, O otherwise |
//! | Einzelbuchung gewünscht | O if "Einzelbuchung erlaubt" = J, N otherwise |
//!
//! The document's `<CtrlSum>` "muss - zwecks späterer besserer
//! Identifikation der SEPA-Sammellastschrift bei einer Bestandsabfrage -
//! befüllt sein"; a batch can only be changed by cancelling it and
//! submitting it again [Messages C.10.3.2.2].

use super::{SequenceLeadTimes, confirmation, family, parameters};
use crate::types::SepaDescriptor;
use crate::v3::segment::element::{An, Bytes, Num};
use crate::v3::segment::group::{Btg, Kti};

/// Declares the request of a batch of direct debits in one version.
macro_rules! batch_order {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international (`kti`, M): the creditor's
                /// account, with the IBAN and BIC of the document.
                account: Kti [M personal],
                /// Summenfeld (`btg`, C: M if "Summenfeld benötigt" = J, O
                /// otherwise): the sum of all amounts, `<CtrlSum>` of the
                /// document.
                control_sum: Option<Btg> [C],
                /// Einzelbuchung gewünscht (`jn`, C: O if "Einzelbuchung
                /// erlaubt" = J, N otherwise).
                single_booking: Option<bool> [C],
                /// SEPA Descriptor (`an ..256`, M): a pain.008 schema the
                /// bank lists in HISPAS.
                descriptor: SepaDescriptor [M],
                /// SEPA pain message (`bin ..`, M): the pain.008 document
                /// with all debits.
                document: Bytes [M personal],
            }
        }
    };
}

crate::group! {
    /// The parameters of version 1 of the submission of batches [Messages D
    /// "Parameter terminierte SEPA-Sammellastschrift einreichen",
    /// "Parameter terminierte SEPA-Firmensammellastschrift einreichen",
    /// version 1].
    ///
    /// Wire form: `2:90:5:90:1000:J:N`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct BatchDebitParametersV1 {
        /// The lead times by sequence type, as for single debits.
        lead_times: SequenceLeadTimes [M],
        /// Maximale Anzahl DirectDebitTransferTransactionInformation (`num
        /// ..7`, M): debits per batch, 0 for no limit.
        max_transactions: Num<7> [M],
        /// Summenfeld benötigt (`jn`, M).
        control_sum_required: bool [M],
        /// Einzelbuchung erlaubt (`jn`, M).
        single_booking_allowed: bool [M],
    }
}

crate::group! {
    /// The parameters of version 2 of the submission of batches [Messages D,
    /// as [`BatchDebitParametersV1`], version 2]: the lead times coded
    /// ([`lead`](super::lead)), the purpose codes and the schemas.
    ///
    /// Wire form: `0;0;2;120000:0;0;90:1000:J:N`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct BatchDebitParametersV2 {
        /// Minimale Vorlaufzeit SEPA-Lastschrift / -Firmenlastschrift
        /// (`an ..99`, M).
        min_lead_times: An<99> [M],
        /// Maximale Vorlaufzeit SEPA-Lastschrift / -Firmenlastschrift
        /// (`an ..99`, M).
        max_lead_times: An<99> [M],
        /// Maximale Anzahl DirectDebitTransferTransactionInformation (`num
        /// ..7`, M).
        max_transactions: Num<7> [M],
        /// Summenfeld benötigt (`jn`, M).
        control_sum_required: bool [M],
        /// Einzelbuchung erlaubt (`jn`, M).
        single_booking_allowed: bool [M],
        /// Zulässige Purpose Codes (`an ..4096`, O).
        purpose_codes: Option<An<4096>> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

batch_order! {
    /// Terminierte SEPA-Sammellastschrift einreichen, version 1: Messages
    /// C.10.3.2.2.1 "Kundenauftrag". Local instrument `CORE` only.
    HkdmeV1: "HKDME" version 1
}

batch_order! {
    /// Terminierte SEPA-Sammellastschrift einreichen, version 2: Messages
    /// C.10.3.2.2.2 "Kundenauftrag".
    HkdmeV2: "HKDME" version 2
}

confirmation! {
    /// Einreichung terminierter SEPA-Sammellastschrift bestätigen, version
    /// 1: Messages C.10.3.2.2.1 "Kreditinstitutsrückmeldung".
    HidmeV1: "HIDME" version 1
}

confirmation! {
    /// Einreichung terminierter SEPA-Sammellastschrift bestätigen, version
    /// 2: Messages C.10.3.2.2.2 "Kreditinstitutsrückmeldung".
    HidmeV2: "HIDME" version 2
}

parameters! {
    /// Terminierte SEPA-Sammellastschrift einreichen Parameter, version 1:
    /// Messages C.10.3.2.2.1 "Bankparameterdaten".
    HidmesV1: "HIDMES" version 1, BatchDebitParametersV1
}

parameters! {
    /// Terminierte SEPA-Sammellastschrift einreichen Parameter, version 2:
    /// Messages C.10.3.2.2.2 "Bankparameterdaten".
    HidmesV2: "HIDMES" version 2, BatchDebitParametersV2
}

batch_order! {
    /// Terminierte SEPA-Firmensammellastschrift einreichen, version 1:
    /// Messages C.10.3.3.2.1 "Kundenauftrag". Local instrument `B2B` only.
    HkbmeV1: "HKBME" version 1
}

batch_order! {
    /// Terminierte SEPA-Firmensammellastschrift einreichen, version 2:
    /// Messages C.10.3.3.2.2 "Kundenauftrag". Local instrument `B2B` only.
    HkbmeV2: "HKBME" version 2
}

confirmation! {
    /// Einreichung terminierter SEPA-Firmensammellastschrift bestätigen,
    /// version 1: Messages C.10.3.3.2.1 "Kreditinstitutsrückmeldung".
    HibmeV1: "HIBME" version 1
}

confirmation! {
    /// Einreichung terminierter SEPA-Firmensammellastschrift bestätigen,
    /// version 2: Messages C.10.3.3.2.2 "Kreditinstitutsrückmeldung".
    HibmeV2: "HIBME" version 2
}

parameters! {
    /// Terminierte SEPA-Firmensammellastschrift einreichen Parameter,
    /// version 1: Messages C.10.3.3.2.1 "Bankparameterdaten".
    HibmesV1: "HIBMES" version 1, BatchDebitParametersV1
}

parameters! {
    /// Terminierte SEPA-Firmensammellastschrift einreichen Parameter,
    /// version 2: Messages C.10.3.3.2.2 "Bankparameterdaten".
    HibmesV2: "HIBMES" version 2, BatchDebitParametersV2
}

family! {
    /// HKDME, all implemented versions.
    Hkdme: "HKDME" { V1(HkdmeV1) = 1, V2(HkdmeV2) = 2 }
}

family! {
    /// HIDME, all implemented versions.
    Hidme: "HIDME" { V1(HidmeV1) = 1, V2(HidmeV2) = 2 }
}

family! {
    /// HIDMES, all implemented versions.
    Hidmes: "HIDMES" { V1(HidmesV1) = 1, V2(HidmesV2) = 2 }
}

family! {
    /// HKBME, all implemented versions.
    Hkbme: "HKBME" { V1(HkbmeV1) = 1, V2(HkbmeV2) = 2 }
}

family! {
    /// HIBME, all implemented versions.
    Hibme: "HIBME" { V1(HibmeV1) = 1, V2(HibmeV2) = 2 }
}

family! {
    /// HIBMES, all implemented versions.
    Hibmes: "HIBMES" { V1(HibmesV1) = 1, V2(HibmesV2) = 2 }
}
