//! Exact documents for given payments: the canonical form, and the rules
//! that decide each element. Every expected document validates against the
//! official schema (`schema.rs`).

use kontofux_fints_formats::Format;
use kontofux_fints_formats::detect;

use super::{batch, instant, scheduled, schema, single, write, written};
use crate::support::vector;

fn expected(path: &str) -> String {
    String::from_utf8(vector(path)).unwrap()
}

#[test]
fn a_single_transfer_as_soon_as_possible_is_written_exactly() {
    // [Messages C.10.2.1]: "In das Mussfeld RequestedExecutionDate
    // <ReqdExctnDt> ist der 1999-01-01 einzustellen"; [DK 2.2.1.5]: without
    // BIC the debtor agent is "the constant NOTPROVIDED"; [DK 2.2.1.6]:
    // EndToEndId NOTPROVIDED where the debtor gives none; ChrgBr SLEV on
    // the payment information level only; NbOfTxs and CtrlSum on both
    // levels ([DK 2.1]).
    assert_eq!(written(&single(), "pain.001.001.09"), expected("pain001/single_v09.xml"));
}

#[test]
fn the_same_transfer_is_written_in_the_older_schemas() {
    // pain.001.001.03 and the German variant pain.001.003.03: BIC instead
    // of BICFI, ReqdExctnDt a plain date.
    assert_eq!(written(&single(), "pain.001.001.03"), expected("pain001/single_v03.xml"));
    assert_eq!(written(&single(), "pain.001.003.03"), expected("pain001/single_v003_03.xml"));
}

#[test]
fn a_scheduled_transfer_carries_its_date_bics_references_and_purpose() {
    // [Messages C.10.2.2.1] scheduled transfers: ReqdExctnDt is the date of
    // execution; [DK 2.2.1.5] DbtrAgt/BICFI; [DK 2.2.1.6] CdtrAgt, Purp;
    // [DK 2.2.1.7] Strd/CdtrRefInf with Tp/CdOrPrtry/Cd SCOR. The
    // apostrophe of the name is written as it is.
    assert_eq!(written(&scheduled(), "pain.001.001.09"), expected("pain001/scheduled_v09.xml"));
}

#[test]
fn a_batch_carries_the_batch_booking_request_category_purpose_and_sums() {
    // [Messages C.10.3.1.1]: several CdtTrfTxInf in the one PmtInf;
    // [Messages C.10.2]: BtchBookg as requested; [DK 2.2.1.5] CtgyPurp in
    // PmtTpInf; NbOfTxs and CtrlSum the count and sum of the transfers.
    assert_eq!(written(&batch(), "pain.001.001.09"), expected("pain001/batch_v09.xml"));
}

#[test]
fn an_instant_transfer_carries_the_local_instrument_inst() {
    // [DK 2.2.4.1]: "The field LocalInstrument (not allowed in SCT) is a
    // mandatory field and must be filled with the constant INST (it is
    // recommended to fill it on PaymentInformation level)"; [Messages
    // C.10.2.9.1]: 1999-01-01 for an instant payment that is not scheduled.
    assert_eq!(written(&instant(), "pain.001.001.09"), expected("pain001/instant_v09.xml"));
}

#[test]
fn a_request_to_book_one_by_one_is_written_as_asked() {
    // [Messages C.10.2]: "BatchBooking = FALSE darf nur verwendet werden,
    // wenn eine entsprechende Vereinbarung ... besteht": the caller's
    // decision, which the writer writes as asked, in its place after
    // PmtMtd.
    let xml = written(&batch().with_batch_booking(false), "pain.001.001.09");
    assert!(xml.contains("<PmtMtd>TRF</PmtMtd>\n      <BtchBookg>false</BtchBookg>\n"), "{xml}");
}

#[test]
fn an_ordinary_transfer_carries_no_local_instrument() {
    // [DK 2.2.1.5] LclInstrm: "This element group must not be used for
    // SEPA Credit Transfers (SCT)."
    assert!(!written(&single(), "pain.001.001.09").contains("LclInstrm"));
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let first = write(&batch(), "pain.001.001.09").unwrap();
    let second = write(&batch(), "pain.001.001.09").unwrap();
    assert_eq!(first.xml(), second.xml());
}

#[test]
fn a_written_document_names_its_schema_and_is_detected_as_it() {
    let document = write(&single(), "pain.001.001.03").unwrap();
    assert_eq!(document.schema(), schema("pain.001.001.03"));
    assert_eq!(detect(document.xml()), Some(Format::Iso20022(schema("pain.001.001.03"))));
}

#[test]
fn a_written_document_has_no_byte_order_mark() {
    // [DK 2.1]: "Any usage of byte order marks (BOM) is not permitted."
    assert!(written(&single(), "pain.001.001.09").starts_with("<?xml"));
}
