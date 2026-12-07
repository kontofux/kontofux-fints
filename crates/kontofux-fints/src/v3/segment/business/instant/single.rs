//! SEPA-Instant Payment Zahlung: HKIPZ, HIIPZ and HIIPZS in versions 1 and
//! 2 [Messages C.10.2.9.1.1, C.10.2.9.1.2].

use super::{CancellationCode, PurposeCodes, SepaOrderStatus, delete_or_recall};
use crate::types::SepaDescriptor;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::Bytes;
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter SEPA-Instant Payment Zahlung, version 1 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct InstantPaymentParametersV1: may_be_empty {
        /// Zulässige Purpose Codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9): the pain
        /// schemas accepted for instant payments; HISPAS applies if empty.
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::group! {
    /// Parameter SEPA-Instant Payment Zahlung, version 2 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct InstantPaymentParametersV2 {
        /// Umwandlung nach SEPA-Überweisung zulässig erlaubt (`jn`, M): whether
        /// HKIPZ may allow the conversion into a standard transfer.
        conversion_allowed: bool [M],
        /// Zulässige Purpose Codes (`an ..4096`, O).
        purpose_codes: Option<PurposeCodes> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9).
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Zahlung, version 1: Messages C.10.2.9.1.1
    /// "Kundenauftrag".
    pub struct HkipzV1: "HKIPZ" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the ordering account,
        /// with the IBAN and BIC of the document.
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): a pain.001 schema of HIIPZS or
        /// HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document.
        document: Bytes [M personal],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Zahlung, version 2: Messages C.10.2.9.1.2
    /// "Kundenauftrag".
    pub struct HkipzV2: "HKIPZ" version 2, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M).
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M).
        document: Bytes [M personal],
        /// Umwandlung nach SEPA-Überweisung zulässig (`jn`, C: M if
        /// "Umwandlung nach SEPA-Überweisung zulässig erlaubt" (BPD) = J, N
        /// otherwise).
        allow_conversion: Option<bool> [C],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Zahlung rückmelden, version 1: Messages
    /// C.10.2.9.1.1 "Kreditinstitutsrückmeldung".
    pub struct HiipzV1: "HIIPZ" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, M): the id for the status
        /// request HKIPS.
        order_id: OrderId [M],
        /// SEPA-C-Code (`code`, O: 1, 2, 3, 4).
        cancellation: Option<CancellationCode> [O],
        /// Status SEPA-Auftrag (`code`, O: 1 to 9).
        status: Option<SepaOrderStatus> [O],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Zahlung rückmelden, version 2: Messages
    /// C.10.2.9.1.2 "Kreditinstitutsrückmeldung".
    pub struct HiipzV2: "HIIPZ" version 2, Response, check = hiipz2_rules {
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
        /// SEPA-C-Code (`code`, O: 3, 4 only).
        cancellation: Option<CancellationCode> [O],
        /// Status SEPA-Auftrag (`code`, O: 1 to 9).
        status: Option<SepaOrderStatus> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Instant Payment Zahlung Parameter, version 1: Messages
    /// C.10.2.9.1.1 "Bankparameterdaten".
    HiipzsV1: "HIIPZS" version 1, InstantPaymentParametersV1
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Instant Payment Zahlung Parameter, version 2: Messages
    /// C.10.2.9.1.2 "Bankparameterdaten".
    HiipzsV2: "HIIPZS" version 2, InstantPaymentParametersV2
}

fn hiipz2_rules(hiipz: &HiipzV2, _: Direction) -> Result<(), Violation> {
    delete_or_recall(hiipz.cancellation)
}
