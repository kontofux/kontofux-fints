//! Orderstreichung: HKWPS, HIWPS and HIWPSS in version 3
//! [Messages C.4.1.4].
//!
//! The cancellation names the order by its Auftragsidentifikation or its
//! Ordernummer, at least one ("M: „Ordernummer“ leer"). It holds only as far
//! as the order was not executed in the meantime: status 1 or 2 in the
//! answer does not mean that the order is cancelled, only the order status
//! says so [Messages C.4.1.4 note, D "Wertpapierorderstatus"]. A bank may
//! hold the cancellation back for important information as for an order
//! (3060, "Erneutes Senden erforderlich").
//!
//! Return codes [Messages C.4.1.4]: 0010, 0020 "Auftrag gestrichen", 3060,
//! 9010 "Streichung … nicht möglich, da Order bereits ausgeführt wurde",
//! 9210.

use super::{ImportantInformation, InformationReference, OrderStatus, family, one_identifier};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::Txt;
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Ktv;

crate::group! {
    /// Parameter Wertpapierorderstreichung, group version 2 [Messages D].
    ///
    /// Wire form: `J:N`.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct CancellationParameters {
        /// Depot erforderlich (`jn`, M).
        depot_required: bool [M],
        /// Wichtige Informationen verpflichtend (`jn`, M).
        information_mandatory: bool [M],
    }
}

crate::segment! {
    /// Wertpapierorderstreichung, version 3: Messages C.4.1.4
    /// "Kundenauftrag".
    pub struct HkwpsV3: "HKWPS" version 3, Request, check = hkwps_rules {
        /// Depot (`ktv`, C): M if "Depot erforderlich" (BPD) = `J`, O
        /// otherwise; the depot of the order.
        depot: Option<Ktv> [C personal],
        /// Auftragsidentifikation (`an ..99`, C): M if "Ordernummer" is
        /// empty, O otherwise.
        order_id: Option<OrderId> [C],
        /// Ordernummer (`an ..99`, C): M if "Auftragsidentifikation" is
        /// empty, O otherwise.
        order_number: Option<OrderId> [C],
        /// Referenz auf wichtige Informationen (DEG version 2, C, up to 99):
        /// as for the order.
        information: Vec<InformationReference> [C *99],
    }
}

crate::segment! {
    /// Wertpapierorderstreichung bestätigen, version 3: Messages C.4.1.4
    /// "Kreditinstitutsrückmeldung".
    pub struct HiwpsV3: "HIWPS" version 3, Response {
        /// Erneutes Senden erforderlich (`jn`, M).
        resend_required: bool [M],
        /// Auftragsidentifikation (`an ..99`, O).
        order_id: Option<OrderId> [O],
        /// Ordernummer (`an ..99`, O).
        order_number: Option<OrderId> [O],
        /// Wertpapierorderstatus (`code ..2`, element version 2, O: 0 to 11).
        status: Option<OrderStatus> [O],
        /// Auftragsbezogene Informationen (`txt ..2048`, O).
        information: Option<Txt<2048>> [O personal],
        /// Wichtige Informationen (DEG version 2, O, up to 99).
        important_information: Vec<ImportantInformation> [O *99],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Wertpapierorderstreichung Parameter, version 3: Messages C.4.1.4
    /// "Bankparameterdaten".
    HiwpssV3: "HIWPSS" version 3, CancellationParameters
}

family!(
    /// HKWPS, all implemented versions.
    Hkwps: "HKWPS", V3(HkwpsV3) = 3
);
family!(
    /// HIWPS, all implemented versions.
    Hiwps: "HIWPS", V3(HiwpsV3) = 3
);
family!(
    /// HIWPSS, all implemented versions.
    Hiwpss: "HIWPSS", V3(HiwpssV3) = 3
);

/// [Messages C.4.1.4] the order is named by at least one identifier.
fn hkwps_rules(hkwps: &HkwpsV3, _: Direction) -> Result<(), Violation> {
    one_identifier(hkwps.order_id.as_ref(), hkwps.order_number.as_ref())
}
