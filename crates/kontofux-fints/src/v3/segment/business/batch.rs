//! SEPA-Sammelüberweisung einreichen: HKCCM and HICCMS in version 1
//! [Messages C.10.3.1.1].
//!
//! Version 1 is the only version of both segments in the 2022 document
//! [Messages E.1 "Übersicht der Segmente", no. 370, 371], so it is the only one
//! implemented. There is no HICCM: the bank answers without a data segment,
//! with return codes such as 3210/3220 (accepted or executed with faulty
//! single positions) or 9220 for one rejected transaction [Messages
//! C.10.3.1.1 "Kreditinstitutsrückmeldung"].
//!
//! The pain.001 document carries all transactions; the rules of
//! [`transfer`](super::transfer) for the document apply, in particular
//! `<ReqdExctnDt>` 1999-01-01.
//!
//! # Conditions that depend on the BPD
//!
//! Two elements of HKCCM are conditional on [`BatchTransferParameters`] of
//! the bank, which a segment codec cannot see; the engine checks them
//! against the BPD when it builds the order:
//!
//! | Element | Condition |
//! |---|---|
//! | Summenfeld | M if "Summenfeld benötigt" = J, O otherwise |
//! | Einzelbuchung gewünscht | O if "Einzelbuchung erlaubt" = J, N otherwise |
//!
//! "Einzelbuchung gewünscht" only matters for pain versions without
//! `<BtchBookg>` and "sollte daher nicht mehr verwendet werden"; for newer
//! versions only `<BtchBookg>` in the document counts, and a bank ignores
//! "Einzelbuchung erlaubt" (Messages D "Einzelbuchung gewünscht",
//! "Einzelbuchung erlaubt").

use crate::types::{SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::{Btg, Kti};

crate::group! {
    /// Parameter SEPA-Sammelüberweisung (Messages D, version 1).
    #[derive(Clone, PartialEq, Eq)]
    pub struct BatchTransferParameters {
        /// Maximale Anzahl CreditTransferTransactionInformation (`num ..7`, M):
        /// transactions per batch, 0 for no limit.
        max_transactions: Num<7> [M],
        /// Summenfeld benötigt (`jn`, M): whether HKCCM must carry the sum of
        /// the amounts.
        control_sum_required: bool [M],
        /// Einzelbuchung erlaubt (`jn`, M): whether the client may ask for
        /// single bookings on the statement.
        single_booking_allowed: bool [M],
    }
}

crate::segment! {
    /// SEPA-Sammelüberweisung, version 1: Messages C.10.3.1.1
    /// "Kundenauftrag".
    pub struct HkccmV1: "HKCCM" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the ordering account,
        /// with the IBAN and BIC of the document.
        account: Kti [M personal],
        /// Summenfeld (`btg`, C: M if "Summenfeld benötigt" = J, O
        /// otherwise): the sum of all amounts, `<CtrlSum>` of the document.
        /// Never negative.
        control_sum: Option<Btg> [C],
        /// Einzelbuchung gewünscht (`jn`, C: O if "Einzelbuchung erlaubt" =
        /// J, N otherwise). Absent means single bookings are not wanted.
        single_booking: Option<bool> [C],
        /// SEPA Descriptor (`an ..256`, M): a pain.001 schema the bank lists
        /// in HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document with all
        /// transactions.
        document: Bytes [M personal],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Sammelüberweisung Parameter, version 1: Messages C.10.3.1.1
    /// "Bankparameterdaten".
    HiccmsV1: "HICCMS" version 1, BatchTransferParameters
}

/// HKCCM, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkccm {
    /// Version 1.
    V1(HkccmV1),
}

impl Family for Hkccm {
    const ID: SegmentId = SegmentId::from_static("HKCCM");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICCMS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiccms {
    /// Version 1.
    V1(HiccmsV1),
}

impl Family for Hiccms {
    const ID: SegmentId = SegmentId::from_static("HICCMS");
    const IMPLEMENTED: &'static [u16] = &[1];
}
