//! Namensabgleich Prüfauftrag: HKVPP, HIVPP and HIVPPS in version 1
//! (VOP C.10.7.1.1).

use super::{Notice, PollingId, ReportDelivery, ReportDescriptors, ReportFormats, SingleResult, VopId};
use crate::types::{SegmentId, SepaDescriptor, Touchdown};
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Tsp;

crate::segment! {
    /// Namensabgleich Prüfauftrag, version 1: VOP C.10.7.1.1 Kundenauftrag.
    /// Sent with the payment order it checks; needs no TAN of its own.
    ///
    /// To fetch a result in several parts, HKVPP is sent again alone with
    /// the touchdown point of code 3040 and the polling id of the previous
    /// HIVPP, until a HIVPP with VoP-ID arrives. Enforced when writing: the
    /// polling id only with a touchdown point (N otherwise), and the maximum
    /// number of entries above 0.
    pub struct HkvppV1: "HKVPP" version 1, Request, check = hkvpp_rules {
        /// Unterstützte Payment Status Reports (M).
        reports: ReportDescriptors [M],
        /// Polling-ID (`bin ..`, C: M with a touchdown point when the bank
        /// sent a polling id, N otherwise).
        polling_id: Option<PollingId> [C],
        /// Maximale Anzahl Einträge (`num ..4`, C: > 0; O if the bank
        /// parameter "Eingabe Anzahl Einträge erlaubt" is `J`, N otherwise).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C: M if the bank returned one, N
        /// otherwise).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Namensabgleich Prüfergebnis, version 1: VOP C.10.7.1.1
    /// Kreditinstitutsrückmeldung, reference segment HKVPP.
    ///
    /// The result is either a pain.002 (`report`, with its descriptor) or
    /// the [`SingleResult`] of a single payment, never both; a HIVPP with
    /// neither is allowed where no result can exist (SRZ opt-out, SRZ direct
    /// debits). With the touchdown mechanism the VoP-ID and its validity
    /// arrive only in the last HIVPP. Enforced when writing (first element
    /// in table order that breaks its rule): `vop_id_valid_until` N without
    /// `vop_id`; `report_descriptor` M with `report`, N without; `report` N
    /// with `result`.
    pub struct HivppV1: "HIVPP" version 1, Response, check = hivpp_rules {
        /// VOP-ID (`bin ..`, C: M once the report or result is completely
        /// transmitted, N otherwise).
        vop_id: Option<VopId> [C],
        /// VOP-ID gültig bis (`tsp`, C: O with a VoP-ID, N otherwise): until
        /// when the bank keeps the checked order, for example for further
        /// signatures.
        vop_id_valid_until: Option<Tsp> [C],
        /// Polling-ID (`bin ..`, O).
        polling_id: Option<PollingId> [O],
        /// Payment Status Report Descriptor (`an ..256`, C: M with a report,
        /// N otherwise).
        report_descriptor: Option<SepaDescriptor> [C],
        /// Payment Status Report (`bin ..`, C: O without a single result, N
        /// otherwise): the pain.002 with the result per transaction.
        report: Option<Bytes> [C personal],
        /// Ergebnis VOP-Prüfung Einzeltransaktion (C: O without a report, N
        /// otherwise).
        result: Option<SingleResult> [C personal],
        /// Aufklärungstext Autorisierung trotz Abweichung (`an ..65535`, O):
        /// must be shown to the customer.
        notice: Option<Notice> [O],
        /// Wartezeit vor nächster Abfrage (`num 1`, O): seconds before the
        /// next HKVPP may be sent.
        wait: Option<Num<1>> [O],
    }
}

crate::group! {
    /// Parameter Namensabgleich Prüfauftrag (VOP D, DEG version 1).
    #[derive(Clone, PartialEq, Eq)]
    pub struct CheckParameters {
        /// Maximale Anzahl CreditTransferTransactionInformation Opt-In
        /// (`num ..7`, M): transactions of one batch that may be checked; 0 is
        /// unlimited.
        max_transactions: Num<7> [M],
        /// Aufklärungstext strukturiert (`jn`, M): whether the notice may carry
        /// formatting tags.
        structured_notice: bool [M],
        /// Art der Lieferung Payment Status Report (`code 1`, M).
        delivery: ReportDelivery [M],
        /// Sammelzahlungen mit einem Auftrag erlaubt (`jn`, M): whether a batch
        /// with one payment is accepted. Such a batch always needs HKVPP, never
        /// HKVOO.
        single_order_batches: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKVPP may limit
        /// the number of entries.
        max_entries_allowed: bool [M],
        /// Unterstützte Payment Status Report Datenformate (`an ..1024`, M).
        report_formats: ReportFormats [M],
        /// VOP-pflichtiger Zahlungsverkehrsauftrag (`an ..6`, M, 1 or more): the
        /// order segments that need HKVPP/HKVPA or HKVOO, in upper case.
        orders: Vec<SegmentId> [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Namensabgleich Prüfauftrag Parameter, version 1: VOP C.10.7.1.1
    /// Bankparameterdaten. Its presence in the BPD (with HIVPAS and HIVOOS)
    /// says that the bank supports Verification of Payee.
    HivppsV1: "HIVPPS" version 1, CheckParameters
}

/// [VOP C.10.7.1.1] Polling-ID: N without a touchdown point.
fn hkvpp_rules(hkvpp: &HkvppV1, _: Direction) -> Result<(), Violation> {
    if hkvpp.polling_id.is_some() && hkvpp.touchdown.is_none() {
        return Err(Violation::not_allowed("polling_id"));
    }
    Ok(())
}

/// [VOP C.10.7.1.1] when writing: VOP-ID gültig bis N without VoP-ID;
/// Payment Status Report Descriptor M with a report, N without; Payment
/// Status Report N with a single result.
fn hivpp_rules(hivpp: &HivppV1, direction: Direction) -> Result<(), Violation> {
    if direction == Direction::Decode {
        return Ok(());
    }
    if hivpp.vop_id_valid_until.is_some() && hivpp.vop_id.is_none() {
        return Err(Violation::not_allowed("vop_id_valid_until"));
    }
    match (hivpp.report_descriptor.is_some(), hivpp.report.is_some()) {
        (false, true) => return Err(Violation::missing("report_descriptor")),
        (true, false) => return Err(Violation::not_allowed("report_descriptor")),
        _ => {}
    }
    if hivpp.report.is_some() && hivpp.result.is_some() {
        return Err(Violation::not_allowed("report"));
    }
    Ok(())
}
