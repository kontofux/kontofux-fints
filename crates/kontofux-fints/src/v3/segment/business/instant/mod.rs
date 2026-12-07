//! SEPA Instant Payment: the single payment HKIPZ, HIIPZ, HIIPZS
//! [Messages C.10.2.9.1] and the batch HKIPM, HIIPM, HIIPMS
//! [Messages C.10.3.5.1], each in versions 1 and 2.
//!
//! # Versions
//!
//! The 2022 document defines versions 1 and 2 of all six segments
//! [Messages E.1 "Übersicht der Segmente", no. 351 to 353, 360 to 362]; both are
//! implemented, so the catalog can use version 2 where a bank offers it and
//! still serve banks that only offer version 1. Version 2 adds:
//!
//! - in the request, "Umwandlung nach SEPA-Überweisung zulässig" (`jn`, C):
//!   the customer allows the bank to execute a payment that cannot be made
//!   instantly (payee's bank not reachable, instant limit too low) as a
//!   standard SEPA transfer, answered with return code 3270. Such a payment
//!   gets no instant status afterwards; the user must be told to check the
//!   account statement [Messages C.10.2.9.1.2, C.10.3.5.1.2]. In a batch the
//!   flag holds for all of its payments;
//! - in the parameters, "Umwandlung nach SEPA-Überweisung zulässig erlaubt"
//!   (`jn`, M): whether the bank accepts that instruction;
//! - in HIIPZ, the SEPA-C-Code is restricted to 3 and 4 (version 1: 1 to 4).
//!
//! # Conditions that depend on the BPD
//!
//! The conditional elements of the requests depend on the bank's parameter
//! segment, which a segment codec cannot see; the engine checks them
//! against the BPD:
//!
//! | Element | Condition |
//! |---|---|
//! | Summenfeld (HKIPM) | M if "Summenfeld benötigt" = J, O otherwise |
//! | Umwandlung nach SEPA-Überweisung zulässig (version 2) | M if "… erlaubt" = J, N otherwise |
//!
//! The pain.001 document follows the rules of
//! [`transfer`](super::transfer), in particular `<ReqdExctnDt>` 1999-01-01;
//! its schema is one of HIIPZS/HIIPMS or, if they list none, of HISPAS.
//!
//! The status request of a single payment, HKIPS, HIIPS and HIIPSS
//! [Messages C.10.2.9.2], is the module `status`; that of a batch (HKISS)
//! is a further transaction, not implemented.

mod batch;
mod single;
mod status;

pub use self::batch::{
    HiipmV1, HiipmV2, HiipmsV1, HiipmsV2, HkipmV1, HkipmV2, InstantBatchParametersV1, InstantBatchParametersV2,
};
pub use self::single::{
    HiipzV1, HiipzV2, HiipzsV1, HiipzsV2, HkipzV1, HkipzV2, InstantPaymentParametersV1, InstantPaymentParametersV2,
};
pub use self::status::{Hiips, HiipsV1, Hiipss, HiipssV1, Hkips, HkipsV1, InstantStatusParameters};

use crate::types::SegmentId;
use crate::v3::segment::Family;
use crate::v3::segment::element::An;
use crate::v3::segment::field::Violation;

/// Zulässige Purpose Codes (`an ..4096`, Messages D): the ISO 20022 purpose
/// codes (`<Purp><Cd>`) a bank accepts in the document, separated by
/// semicolons, for example `CASH;SALA`. One data element on the wire; the
/// codec keeps it as sent.
pub type PurposeCodes = An<4096>;

code_enum! {
    /// SEPA-C-Code, element version 2 (Messages D): how the execution of an
    /// order can still be prevented ("C" for cancellation). Which values a
    /// segment allows is restricted per segment version; a value outside
    /// that restriction is refused when reading and writing.
    pub enum CancellationCode {
        /// Reversal.
        Reversal = "1",
        /// Revocation.
        Revocation = "2",
        /// Delete.
        Delete = "3",
        /// Recall.
        Recall = "4",
    }
}

code_enum! {
    /// Status SEPA-Auftrag, element version 2 (Messages D): the state of an
    /// order.
    pub enum SepaOrderStatus {
        /// In Terminierung: waiting for its execution date.
        Scheduled = "1",
        /// Abgelehnt von erster Inkassostelle.
        RejectedByFirstAgent = "2",
        /// In Bearbeitung.
        InProgress = "3",
        /// Creditoren-seitig verarbeitet, Buchung veranlasst.
        ProcessedByCreditor = "4",
        /// R-Transaktion wurde veranlasst.
        RTransaction = "5",
        /// Auftrag fehlgeschlagen.
        Failed = "6",
        /// Auftrag ausgeführt; Geld für den Zahlungsempfänger verfügbar.
        Executed = "7",
        /// Abgelehnt durch Zahlungsdienstleister des Zahlers.
        RejectedByPayerBank = "8",
        /// Abgelehnt durch Zahlungsdienstleister des Zahlungsempfängers.
        RejectedByPayeeBank = "9",
    }
}

/// HKIPZ, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkipz {
    /// Version 1 (Messages C.10.2.9.1.1).
    V1(HkipzV1),
    /// Version 2: with the conversion flag (Messages C.10.2.9.1.2).
    V2(HkipzV2),
}

impl Family for Hkipz {
    const ID: SegmentId = SegmentId::from_static("HKIPZ");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HIIPZ, all implemented versions: the answer has the version of the
/// request (Formals B.7.4).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiipz {
    /// Version 1.
    V1(HiipzV1),
    /// Version 2.
    V2(HiipzV2),
}

impl Family for Hiipz {
    const ID: SegmentId = SegmentId::from_static("HIIPZ");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HIIPZS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiipzs {
    /// Version 1.
    V1(HiipzsV1),
    /// Version 2.
    V2(HiipzsV2),
}

impl Family for Hiipzs {
    const ID: SegmentId = SegmentId::from_static("HIIPZS");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HKIPM, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkipm {
    /// Version 1 (Messages C.10.3.5.1.1).
    V1(HkipmV1),
    /// Version 2: with the conversion flag (Messages C.10.3.5.1.2).
    V2(HkipmV2),
}

impl Family for Hkipm {
    const ID: SegmentId = SegmentId::from_static("HKIPM");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HIIPM, all implemented versions: the answer has the version of the
/// request (Formals B.7.4).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiipm {
    /// Version 1.
    V1(HiipmV1),
    /// Version 2.
    V2(HiipmV2),
}

impl Family for Hiipm {
    const ID: SegmentId = SegmentId::from_static("HIIPM");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// HIIPMS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiipms {
    /// Version 1.
    V1(HiipmsV1),
    /// Version 2.
    V2(HiipmsV2),
}

impl Family for Hiipms {
    const ID: SegmentId = SegmentId::from_static("HIIPMS");
    const IMPLEMENTED: &'static [u16] = &[1, 2];
}

/// SEPA-C-Code 3 or 4 only: HIIPZ version 2 [Messages C.10.2.9.1.2] and
/// HIIPM in both versions [Messages C.10.3.5.1.1, C.10.3.5.1.2].
fn delete_or_recall(cancellation: Option<CancellationCode>) -> Result<(), Violation> {
    match cancellation {
        None | Some(CancellationCode::Delete | CancellationCode::Recall) => Ok(()),
        Some(CancellationCode::Reversal | CancellationCode::Revocation | CancellationCode::Other(_)) => {
            Err(Violation::invalid("cancellation"))
        }
    }
}
