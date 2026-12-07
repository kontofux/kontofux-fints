//! Exact documents for given direct debits: the canonical form, and the
//! rules that decide each element. Every expected document validates
//! against the DK's validation subset of its schema (`schema.rs`).

use kontofux_fints_formats::detect;
use kontofux_fints_formats::pain008::SequenceType;
use kontofux_fints_formats::{Decimal, Format};

use super::{amended, b2b_one_off, batch, core_first, initiation, same_bank, schema, swiss, write, written};
use crate::support::vector;

fn expected(path: &str) -> String {
    String::from_utf8(vector(path)).unwrap()
}

#[test]
fn a_first_core_collection_is_written_exactly() {
    // [DK 2.2.2.5]: PmtMtd "Only DD is allowed"; PmtTpInf with SvcLvl SEPA,
    // LclInstrm CORE, SeqTp; ReqdColltnDt; Cdtr, CdtrAcct (IBAN), CdtrAgt;
    // ChrgBr SLEV on the payment information level ("It is recommended, to
    // use this field instead of the field on the level of transaction
    // details"); CdtrSchmeId with the CI and Prtry SEPA on the payment
    // information level. [DK 2.2.2.6]: DbtrAgt "NOTPROVIDED" without a BIC.
    // [DK 2.2.2.7]: MndtId and DtOfSgntr. [Messages C.10.2.5.4.1]: "Als
    // LocalInstrumentSEPACode <LclInstrm><Cd> ist lediglich CORE ...
    // erlaubt" for HKDSE.
    assert_eq!(written(&core_first(), "pain.008.001.08"), expected("pain008/core_first_v08.xml"));
}

#[test]
fn the_same_collection_is_written_in_the_older_schema() {
    // pain.008.001.02 (GBIC 3): BIC instead of BICFI; the rest is the same.
    assert_eq!(written(&core_first(), "pain.008.001.02"), expected("pain008/core_first_v02.xml"));
}

#[test]
fn a_one_off_b2b_collection_carries_its_references_purpose_and_ultimate_parties() {
    // [DK 2.2.2.5]: LclInstrm B2B; UltmtCdtr on the payment information
    // level; CdtrAgt "NOTPROVIDED" without a BIC. [DK 2.2.2.6]: DbtrAgt
    // BICFI, UltmtDbtr, Purp; [DK 2.2.2.9] Strd/CdtrRefInf with SCOR.
    // [Messages C.10.2.6.2.1]: "lediglich B2B für die
    // SEPA-Firmenlastschrift" for HKBSE. The ampersand is escaped.
    assert_eq!(written(&b2b_one_off(), "pain.008.001.08"), expected("pain008/b2b_oneoff_v08.xml"));
}

#[test]
fn a_batch_carries_every_debit_with_the_count_and_sums() {
    // [Messages C.10.3.2.2.1]: several DrctDbtTxInf in the one PmtInf,
    // CtrlSum "muss ... befüllt sein"; [DK 2.2.2.5] BtchBookg as asked.
    assert_eq!(written(&batch(), "pain.008.001.08"), expected("pain008/batch_v08.xml"));
}

#[test]
fn an_amended_mandate_names_what_changed() {
    // [DK 2.2.2.7] AmdmntInd true, AmdmntInfDtls "Mandatory if
    // AmendmentIndicator = True"; [DK 2.2.2.8] OrgnlMndtId, OrgnlCdtrSchmeId
    // with Nm and the old CI, OrgnlDbtrAcct/Id/Othr/Id SMNDA for an account
    // at another bank.
    assert_eq!(written(&amended(), "pain.008.001.08"), expected("pain008/amendment_v08.xml"));
}

#[test]
fn an_account_change_at_the_same_bank_names_the_old_iban() {
    // [DK 2.2.2.8] OrgnlDbtrAcct/Id/IBAN: "Allocation only permitted in the
    // case of an account change where the debtor agent does not change."
    assert_eq!(written(&same_bank(), "pain.008.001.08"), expected("pain008/same_bank_v08.xml"));
}

#[test]
fn a_debtor_outside_the_eea_is_written_with_the_address() {
    // [DK 2.2.2.6] Dbtr/PstlAdr; [DK 2.2.2.10.1] structured in version 08
    // (StrtNm, BldgNb, PstCd, TwnNm, Ctry in the order of the schema); the
    // 2009 schema has Ctry and two AdrLine. EndToEndId NOTPROVIDED where
    // the creditor gives none.
    assert_eq!(written(&swiss(), "pain.008.001.08"), expected("pain008/address_v08.xml"));
    assert_eq!(written(&swiss(), "pain.008.001.02"), expected("pain008/address_v02.xml"));
}

#[test]
fn every_sequence_type_has_its_code() {
    // [DK 2.2.2.5] SeqTp: "Only FRST, RCUR, FNAL, OOFF is permissible."
    for (sequence, code) in [
        (SequenceType::First, "FRST"),
        (SequenceType::Recurring, "RCUR"),
        (SequenceType::Final, "FNAL"),
        (SequenceType::OneOff, "OOFF"),
    ] {
        assert_eq!(sequence.code(), code);
        let xml = written(&core_first().with_sequence(sequence), "pain.008.001.08");
        assert!(xml.contains(&format!("<SeqTp>{code}</SeqTp>")), "{xml}");
    }
}

#[test]
fn a_new_document_is_a_recurring_core_collection() {
    // [DK 2.2.2.5] SeqTp: "The first of a recurrent series of collections
    // can also be identified by RCUR."
    let initiation = initiation("MSG-1");
    assert_eq!(initiation.sequence(), SequenceType::Recurring);
    assert_eq!(initiation.instrument().code(), "CORE");
}

#[test]
fn a_request_to_book_one_by_one_is_written_as_asked() {
    // [DK 2.2.2.5] BtchBookg false "Only if a corresponding agreement with
    // the customer for single entries is on hand": the caller's decision.
    let xml = written(&batch().with_batch_booking(false), "pain.008.001.08");
    assert!(xml.contains("<PmtMtd>DD</PmtMtd>\n      <BtchBookg>false</BtchBookg>\n"), "{xml}");
}

#[test]
fn an_unamended_mandate_carries_no_amendment_indicator() {
    // [DK 2.2.2.7] AmdmntInd "Default: False": not written without content.
    assert!(!written(&core_first(), "pain.008.001.08").contains("AmdmntInd"));
}

#[test]
fn the_category_purpose_is_written_in_the_payment_type() {
    // [DK 2.2.2.5] PmtTpInf/CtgyPurp/Cd after SeqTp.
    let xml = written(&core_first().with_category_purpose("SUPP"), "pain.008.001.08");
    assert!(xml.contains("<SeqTp>FRST</SeqTp>\n        <CtgyPurp>\n          <Cd>SUPP</Cd>\n"), "{xml}");
}

#[test]
fn the_document_states_its_sum() {
    // The control sum a batch order is checked against: the sum of the
    // amounts, as the group header says it.
    let document = write(&batch(), "pain.008.001.08").unwrap();
    assert_eq!(document.control_sum_cents(), 7_200);
    assert_eq!(Decimal::new(document.control_sum_cents(), 2).unwrap().to_string(), "72.00");
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let first = write(&batch(), "pain.008.001.08").unwrap();
    let second = write(&batch(), "pain.008.001.08").unwrap();
    assert_eq!(first.xml(), second.xml());
}

#[test]
fn a_written_document_names_its_schema_and_is_detected_as_it() {
    let document = write(&core_first(), "pain.008.001.02").unwrap();
    assert_eq!(document.schema(), schema("pain.008.001.02"));
    assert_eq!(detect(document.xml()), Some(Format::Iso20022(schema("pain.008.001.02"))));
}

#[test]
fn a_written_document_has_no_byte_order_mark() {
    // [DK 2.1]: "Any usage of byte order marks (BOM) is not permitted."
    assert!(written(&core_first(), "pain.008.001.08").starts_with("<?xml"));
}
