//! Namensabgleich Opt-Out: HKVOO, HIVOO and HIVOOS in version 1 (VOP
//! C.10.7.2).
//!
//! Only non-consumers may waive the check, and only for batches with more
//! than one payment; HIUPD lists the accounts for which HKVOO is allowed.
//! HKVOO needs no TAN. The bank answers with a VoP-ID and a notice, which
//! the customer confirms with HKVPA.

use super::{Notice, VopId};
use crate::types::SegmentId;

crate::segment! {
    /// Namensabgleich Opt-Out, version 1: VOP C.10.7.2 Kundenauftrag. The
    /// segment head only; sent with the batch it applies to.
    pub struct HkvooV1: "HKVOO" version 1, Request {}
}

crate::segment! {
    /// Namensabgleich Opt-Out rückmelden, version 1: VOP C.10.7.2
    /// Kreditinstitutsrückmeldung, reference segment HKVOO.
    pub struct HivooV1: "HIVOO" version 1, Response {
        /// VOP-ID (`bin ..`, M).
        vop_id: VopId [M],
        /// Aufklärungstext Opt-Out (`an ..65535`, O): must be shown to the
        /// customer.
        notice: Option<Notice> [O],
    }
}

crate::group! {
    /// Parameter Namensabgleich Opt-Out (VOP D, DEG version 1).
    #[derive(Clone, PartialEq, Eq)]
    pub struct OptOutParameters {
        /// Aufklärungstext strukturiert (`jn`, M).
        structured_notice: bool [M],
        /// Opt-Out Zahlungsverkehrsauftrag (`an ..6`, M, 1 or more): the batch
        /// order segments for which the check may be waived, in upper case.
        orders: Vec<SegmentId> [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Namensabgleich Opt-Out Parameter, version 1: VOP C.10.7.2
    /// Bankparameterdaten.
    HivoosV1: "HIVOOS" version 1, OptOutParameters
}
