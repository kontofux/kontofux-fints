//! Namensabgleich Ausführungsauftrag: HKVPA and HIVPAS in version 1
//! (VOP C.10.7.1.2). The bank answers HKVPA with return codes only.

use super::VopId;

crate::segment! {
    /// Namensabgleich Ausführungsauftrag, version 1: VOP C.10.7.1.2
    /// Kundenauftrag. The customer's confirmation that the payment order is
    /// to be executed despite the result of the check (or without a check,
    /// after an opt-out). Sent with the same payment order as the HKVPP or
    /// HKVOO before it; the original pain message is submitted again.
    ///
    /// The table gives the VoP-ID the type `DEG`; it is the single data
    /// element `VOP-ID` of VOP D, as in HIVPP.
    pub struct HkvpaV1: "HKVPA" version 1, Request {
        /// VOP-ID (`bin ..`, M): the value of HIVPP or HIVOO, unchanged.
        vop_id: VopId [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Namensabgleich Ausführungsauftrag Parameter, version 1: VOP
    /// C.10.7.1.2 Bankparameterdaten. No parameters of its own.
    HivpasV1: "HIVPAS" version 1
}
