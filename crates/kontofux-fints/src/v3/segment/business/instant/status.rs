//! SEPA-Instant Payment Status: HKIPS, HIIPS and HIIPSS in version 1
//! [Messages C.10.2.9.2].
//!
//! The client asks for the state of an instant payment it submitted before,
//! by the order id of `HIIPZ`. A client that submits instant payments must
//! offer it ("Realisierung Kunde: verpflichtend, wenn der Geschäftsvorfall
//! „SEPA-Instant Payment Zahlung“ unterstützt wird"); return code 3045 asks
//! for another query.

use super::{CancellationCode, SepaOrderStatus};
use crate::types::{SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::business::standing::SupportedPainMessages;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter SEPA-Instant Payment Status, group version 1 [Messages D].
    ///
    /// Wire form: `5` or `5:urn?:iso?:…:pain.001.001.09`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct InstantStatusParameters {
        /// Mindestwartezeit (`num ..2`, M): seconds before a query can
        /// expect news [Messages D "Mindestwartezeit"].
        min_wait: Num<2> [M],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9); HISPAS
        /// applies if empty.
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Status anfordern, version 1: Messages
    /// C.10.2.9.2 "Kundenauftrag".
    pub struct HkipsV1: "HKIPS" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the debited account.
        account: Kti [M personal],
        /// Unterstützte SEPA pain messages (M): the schemas the client
        /// reads, for the payment the bank may send back.
        formats: SupportedPainMessages [M],
        /// Auftragsidentifikation (`an ..99`, M): from `HIIPZ`.
        order_id: OrderId [M],
    }
}

crate::segment! {
    /// SEPA-Instant Payment Status rückmelden, version 1: Messages
    /// C.10.2.9.2 "Kreditinstitutsrückmeldung".
    pub struct HiipsV1: "HIIPS" version 1, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, O).
        descriptor: Option<SepaDescriptor> [O],
        /// SEPA pain message (`bin ..`, O): the payment as the bank holds it.
        document: Option<Bytes> [O personal],
        /// Auftragsidentifikation (`an ..99`, M).
        order_id: OrderId [M],
        /// SEPA-C-Code (`code`, O: 1 to 4).
        cancellation: Option<CancellationCode> [O],
        /// Status SEPA-Auftrag (`code`, O: 1 to 9).
        status: Option<SepaOrderStatus> [O],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Instant Payment Status Parameter, version 1: Messages
    /// C.10.2.9.2 "Bankparameterdaten".
    HiipssV1: "HIIPSS" version 1, InstantStatusParameters
}

/// HKIPS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkips {
    /// Version 1.
    V1(HkipsV1),
}

impl Family for Hkips {
    const ID: SegmentId = SegmentId::from_static("HKIPS");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HIIPS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiips {
    /// Version 1.
    V1(HiipsV1),
}

impl Family for Hiips {
    const ID: SegmentId = SegmentId::from_static("HIIPS");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HIIPSS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiipss {
    /// Version 1.
    V1(HiipssV1),
}

impl Family for Hiipss {
    const ID: SegmentId = SegmentId::from_static("HIIPSS");
    const IMPLEMENTED: &'static [u16] = &[1];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::{Conformance, Deviations};
    use crate::types::{Bic, Iban};
    use crate::v3::segment::{DecodeCx, codec};

    fn descriptor() -> SepaDescriptor {
        SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09").unwrap()
    }

    #[test]
    fn hkips_names_account_formats_and_order_id() {
        // [Messages C.10.2.9.2] Kontoverbindung international, Unterstützte
        // SEPA pain messages, Auftragsidentifikation.
        let hkips = HkipsV1 {
            account: Kti {
                iban: Some(Iban::parse("DE89370400440532013000").unwrap()),
                bic: Some(Bic::parse("TESTDEFFXXX").unwrap()),
                number: None,
                subaccount: None,
                bank: None,
            },
            formats: SupportedPainMessages(vec![descriptor()]),
            order_id: OrderId::new("INSTANT-0001").unwrap(),
        };
        let bytes = codec::to_bytes(&hkips, 3, None).unwrap();
        assert_eq!(
            bytes,
            b"HKIPS:3:1+DE89370400440532013000:TESTDEFFXXX+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09+INSTANT-0001'"
        );
    }

    #[test]
    fn hiips_reads_order_id_and_status_without_the_document() {
        let bytes = b"HIIPS:4:1:3+DE89370400440532013000:TESTDEFFXXX+++INSTANT-0001++3'";
        let mut deviations = Deviations::new();
        let mut cx = DecodeCx::new(Conformance::Strict, &mut deviations);
        let hiips = codec::from_bytes::<HiipsV1>(bytes, &mut cx).unwrap().segment;
        assert_eq!(hiips.order_id.as_str(), "INSTANT-0001");
        assert_eq!(hiips.status, Some(SepaOrderStatus::InProgress));
        assert_eq!(hiips.document, None);
    }
}
