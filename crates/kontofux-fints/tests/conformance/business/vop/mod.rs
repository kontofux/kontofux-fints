//! [VOP C.10.7] Namensabgleich (Verification of Payee): the segments of the
//! check (HKVPP, HIVPP, HIVPPS), the confirmation (HKVPA, HIVPAS) and the
//! opt-out (HKVOO, HIVOO, HIVOOS), the result codes of a check, the return
//! codes of [VOP C.10.7, E.8.1] and [Codes], and the flow rules of
//! [VOP E.8.1] that show at segment level.
//!
//! | Module | Subject |
//! |---|---|
//! | [`segments`] | identifier, version, kind; HKVPP, HIVPPS, HKVPA, HIVPAS, opt-out: examples and tables |
//! | [`results`] | HIVPP: every result code, single payment and batch with pain.002, the polling answers, its table |
//! | [`property`] | HIVPP: a generated round-trip property |
//! | [`codes`] | the return codes of Verification of Payee |
//! | [`flow`] | the segment-level rules of the PIN/TAN flow |
//!
//! [VOP] has no wire examples (its flows in E.8 are diagrams): the segments
//! here are built from the tables of C.10.7 and D, with the synthetic payee
//! "Max Mustermann" at [`PAYEE_IBAN`]. Segment numbers are those of the
//! first message of a transfer: HKVPP 3, HKCCS 4, HKTAN 5; bank segments
//! refer to them.

mod codes;
mod flow;
mod property;
mod results;
mod segments;

use kontofux_fints::types::SepaDescriptor;
use kontofux_fints::v3::segment::business::vop::{HivppV1, HkvppV1, ReportDescriptors, SingleResult, VopResult};
use kontofux_fints::v3::segment::element::Bytes;
use kontofux_fints::v3::segment::group::Tsp;

use super::values::{PAYEE_IBAN, bytes, date, descriptor, iban, time};

/// The pain.002 schema of the examples [DFÜ-Abkommen Anlage 3].
pub const PAIN_002: &str = "urn:iso:std:iso:20022:tech:xsd:pain.002.001.10";
/// The payee's name the customer entered (synthetic).
pub const PAYEE_NAME: &str = "Max Mustermann";
/// The name the payee's bank has on record, for a close match (synthetic).
pub const ACTUAL_NAME: &str = "Maximilian Mustermann";
/// A notice text ("Aufklärungstext", synthetic, ASCII).
pub const NOTICE: &str = "Bei Freigabe trotz Abweichung haftet die Bank nicht.";

/// The pain.002 descriptor of the examples.
pub fn pain002_descriptor() -> SepaDescriptor {
    descriptor(PAIN_002)
}

/// A VoP-ID or polling id from its text.
pub fn id(value: &str) -> Bytes {
    bytes(value.as_bytes())
}

/// `@len@data`: a binary data element [Formals H.1.3].
pub fn binary(data: &[u8]) -> Vec<u8> {
    [format!("@{}@", data.len()).as_bytes(), data].concat()
}

/// A minimal synthetic pain.002 with one transaction in `status`
/// [DFÜ-Abkommen Anlage 3, 2.2.3]. It contains the FinTS syntax
/// characters `' + : ?`, which binary data carries unescaped.
pub fn pain002(status: &str) -> Vec<u8> {
    format!(
        "<?xml version='1.0' encoding='UTF-8'?><Document xmlns='{PAIN_002}'><CstmrPmtStsRpt>\
         <GrpHdr><CreDtTm>2026-12-04T12:00:00+01:00</CreDtTm></GrpHdr><OrgnlPmtInfAndSts>\
         <TxInfAndSts><OrgnlEndToEndId>E2E-0001</OrgnlEndToEndId><TxSts>{status}</TxSts>\
         <OrgnlTxRef><Cdtr><Nm>{PAYEE_NAME}</Nm></Cdtr></OrgnlTxRef></TxInfAndSts>\
         </OrgnlPmtInfAndSts></CstmrPmtStsRpt></Document>"
    )
    .into_bytes()
}

/// The validity of the VoP-ID in the examples: `20261204:130000`.
pub fn valid_until() -> Tsp {
    Tsp { date: date(2026, 12, 4), time: Some(time(13, 0, 0)) }
}

/// The first HKVPP: the pain.002 schema the client understands, nothing
/// else.
pub fn hkvpp() -> HkvppV1 {
    HkvppV1 {
        reports: ReportDescriptors(vec![pain002_descriptor()]),
        polling_id: None,
        max_entries: None,
        touchdown: None,
    }
}

/// A HIVPP with nothing set.
pub fn hivpp() -> HivppV1 {
    HivppV1 {
        vop_id: None,
        vop_id_valid_until: None,
        polling_id: None,
        report_descriptor: None,
        report: None,
        result: None,
        notice: None,
        wait: None,
    }
}

/// The single result `result` for the payee, nothing else set.
pub fn single(result: VopResult) -> SingleResult {
    SingleResult {
        iban: iban(PAYEE_IBAN),
        iban_details: None,
        actual_name: None,
        other_identification: None,
        result,
        reason: None,
    }
}
