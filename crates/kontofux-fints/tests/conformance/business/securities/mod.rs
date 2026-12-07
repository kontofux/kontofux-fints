//! [Messages C.4] Wertpapiere: the depot statement HKWPD, HIWPD, HIWPDS 6
//! (C.4.3.1), the depot turnovers HKWDU, HIWDU, HIWDUS 5 (C.4.3.2), the
//! securities order HKWPO, HIWPO, HIWPOS 5 (C.4.1.2.3), the order status
//! HKWSO, HIWSO, HIWSOS 5 (C.4.2.2.3), the order change HKWOA, HIWOA,
//! HIWOAS 4 (C.4.1.3.2) and the cancellation HKWPS, HIWPS, HIWPSS 3
//! (C.4.1.4), with the groups of [Messages D] they use.
//!
//! Versions: the highest of each transaction in the 2022 document
//! [Messages E "Segmentkennungen und Segmentversionen"]. The chapter has no
//! example messages: every example is built strictly from the tables. The
//! SWIFT messages are short synthetic stand-ins with the syntax characters
//! `' + : ? @`, which binary data carries unescaped [Formals H.1.4].
//!
//! The rules between the elements of one segment ("M: „Ordernummer“
//! leer") are the codec's and tested here; the rules that depend on the
//! bank's parameters are the operations' and tested with the golden
//! exchanges and the API.

mod cancel;
mod change;
mod depot;
mod order;
mod status;
mod turnovers;

use std::fmt::Debug;

use kontofux_fints::compat::DeviationKind;
use kontofux_fints::v3::segment::business::securities::{
    ImportantInformation, InformationKind, InformationReference, OrderStatus,
};
use kontofux_fints::v3::segment::element::Txt;
use kontofux_fints::v3::segment::group::Ktv;
use kontofux_fints::v3::segment::{Segment, SegmentError};

use super::values::{bank, date};
use crate::support::segments::{an, decode, decode_tolerant, num};

/// The depot of the examples as `ktv`: `9900000001::280:12345678`.
pub fn depot() -> Ktv {
    Ktv { number: an("9900000001"), subaccount: None, bank: bank() }
}

/// The depot as on the wire.
pub const DEPOT: &str = "9900000001::280:12345678";

/// A synthetic MT 535 fragment with syntax characters in a description.
pub const MT535: &[u8] = b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:97A::SAFE//12345678/9900000001\r\n:16S:GENL\r\n\
:16R:FIN\r\n:35B:ISIN DE000TEST001\r\nO'Neil + Partner: AG?\r\n:16S:FIN\r\n-";

/// A synthetic MT 536 fragment.
pub const MT536: &[u8] = b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:69A::STAT//20261101/20261130\r\n:16S:GENL\r\n-";

/// A synthetic MT 502 (erweitert) stand-in.
pub const MT502: &[u8] = b"\r\n:16R:GENL\r\n:20C::SEME//ORDER'1+2\r\n:23G:NEWM\r\n:16S:GENL\r\n-";

/// "Referenz auf wichtige Informationen": general information of
/// 2026-12-01, version 4: `1::20261201:4`.
pub fn information_ref() -> InformationReference {
    InformationReference { kind: InformationKind::General, category: None, date: date(2026, 12, 1), version: num(4) }
}

/// "Wichtige Informationen" in that version: `1::20261201:4:Hinweis …`.
pub fn important_information() -> ImportantInformation {
    ImportantInformation {
        kind: InformationKind::General,
        category: None,
        date: date(2026, 12, 1),
        version: num(4),
        notice: Txt::new("Bitte beachten Sie die Risikohinweise.").unwrap(),
    }
}

/// `bytes` carry an order state padded with a leading zero: refused with
/// the deviation `PaddedCode` in `Strict` mode, read as `expected` with that
/// one deviation in `Tolerant` mode.
pub fn assert_padded_status<S: Segment + Debug>(
    bytes: &[u8],
    status: impl Fn(&S) -> Option<OrderStatus>,
    expected: Option<OrderStatus>,
) {
    match decode::<S>(bytes) {
        Err(SegmentError::Deviation(deviation)) => assert_eq!(deviation.kind(), DeviationKind::PaddedCode),
        other => panic!("strict mode gave {other:?}"),
    }
    let (result, deviations) = decode_tolerant::<S>(bytes);
    let decoded = result.unwrap_or_else(|error| panic!("tolerant mode gave {error:?}"));
    assert_eq!(status(&decoded.segment), expected);
    assert_eq!(deviations.iter().map(|deviation| deviation.kind()).collect::<Vec<_>>(), [DeviationKind::PaddedCode]);
}
