//! SEPA-Instant Payment Sammelzahlung: HKIPM, HIIPM and HIIPMS in versions
//! 1 and 2 [Messages C.10.3.5.1.1, C.10.3.5.1.2].

use super::delete_or_recall;
use super::{CancellationCode, PurposeCodes};
use crate::types::SepaDescriptor;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kti};

crate::group! {
    /// Parameter SEPA-Instant Payment Sammelzahlung, version 1 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct InstantBatchParametersV1 {
        /// Maximale Anzahl CreditTransferTransactionInformation (`num ..7`, M):
        /// payments per batch, 0 for no limit.
        max_transactions: Num<7> [M],
        /// Summenfeld benötigt (`jn`, M): whether HKIPM must carry the sum of
        /// the amounts.
        control_sum_required: bool [M],
        /// Zulässige Purpose Codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::group! {
    /// Parameter SEPA-Instant Payment Sammelzahlung, version 2 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct InstantBatchParametersV2 {
        /// Maximale Anzahl CreditTransferTransactionInformation (`num ..7`, M).
        max_transactions: Num<7> [M],
        /// Summenfeld benötigt (`jn`, M).
        control_sum_required: bool [M],
        /// Umwandlung nach SEPA-Überweisung zulässig erlaubt (`jn`, M).
        conversion_allowed: bool [M],
        /// Zulässige Purpose Codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Sammelzahlung, version 1: Messages
    /// C.10.3.5.1.1 "Kundenauftrag".
    pub struct HkipmV1: "HKIPM" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the ordering account,
        /// with the IBAN and BIC of the document.
        account: Kti [M personal],
        /// Summenfeld (`btg`, C: M if "Summenfeld benötigt" (BPD) = J, O
        /// otherwise): `<CtrlSum>` of the document. Never negative.
        control_sum: Option<Btg> [C],
        /// SEPA Descriptor (`an ..256`, M): a pain.001 schema of HIIPMS or
        /// HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document with all
        /// payments.
        document: Bytes [M personal],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Sammelzahlung, version 2: Messages
    /// C.10.3.5.1.2 "Kundenauftrag".
    pub struct HkipmV2: "HKIPM" version 2, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Summenfeld (`btg`, C: M if "Summenfeld benötigt" (BPD) = J, O
        /// otherwise). Never negative.
        control_sum: Option<Btg> [C],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M).
        document: Bytes [M personal],
        /// Umwandlung nach SEPA-Überweisung zulässig (`jn`, C: M if
        /// "Umwandlung nach SEPA-Überweisung zulässig erlaubt" (BPD) = J, N
        /// otherwise): holds for every payment of the batch.
        allow_conversion: Option<bool> [C],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Sammelzahlung rückmelden, version 1: Messages
    /// C.10.3.5.1.1 "Kreditinstitutsrückmeldung".
    pub struct HiipmV1: "HIIPM" version 1, Response, check = hiipm1_rules {
        /// Auftragsidentifikation (`an ..99`, M): the id for the status
        /// request HKISS.
        order_id: OrderId [M],
        /// SEPA-C-Code (`code`, O: 3, 4 only).
        cancellation: Option<CancellationCode> [O],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Sammelzahlung rückmelden, version 2: Messages
    /// C.10.3.5.1.2 "Kreditinstitutsrückmeldung".
    pub struct HiipmV2: "HIIPM" version 2, Response, check = hiipm2_rules {
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
        /// SEPA-C-Code (`code`, O: 3, 4 only).
        cancellation: Option<CancellationCode> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Instant Payment Sammelzahlung Parameter, version 1: Messages
    /// C.10.3.5.1.1 "Bankparameterdaten".
    HiipmsV1: "HIIPMS" version 1, InstantBatchParametersV1
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Instant Payment Sammelzahlung Parameter, version 2: Messages
    /// C.10.3.5.1.2 "Bankparameterdaten".
    HiipmsV2: "HIIPMS" version 2, InstantBatchParametersV2
}

fn hiipm1_rules(hiipm: &HiipmV1, _: Direction) -> Result<(), Violation> {
    delete_or_recall(hiipm.cancellation)
}

fn hiipm2_rules(hiipm: &HiipmV2, _: Direction) -> Result<(), Violation> {
    delete_or_recall(hiipm.cancellation)
}
