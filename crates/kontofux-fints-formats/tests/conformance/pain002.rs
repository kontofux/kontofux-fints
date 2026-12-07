//! The pain.002 reader: ISO 20022 customer payment status report with the
//! rules of the German banking industry, DFÜ agreement, appendix 3,
//! version 26.11, 2.2.3 (payment status report) and 2.2.6 (status report of
//! the Verification of Payee) (cited as `[DK 2.2.x]`). In FinTS the report
//! carries the result per transaction ([Messages C.10.4.3] "SEPA-
//! Statusreport"; [VOP]).

use kontofux_fints_formats::iso20022::Schema;
use kontofux_fints_formats::pain002::{self, Status, StatusReport};
use kontofux_fints_formats::{Limits, ReadError};

use crate::support::xsd::validate;
use crate::support::{iban, vector};

fn read(path: &str) -> StatusReport {
    let read = pain002::read(&vector(path), &Limits::default()).unwrap();
    assert!(read.is_clean(), "{path}: {:?}", read.diagnostics);
    read.value
}

#[test]
fn the_report_names_the_document_it_is_about() {
    // [DK 2.2.3.4] OrgnlGrpInfAndSts: OrgnlMsgId, OrgnlMsgNmId, GrpSts.
    let report = read("pain002/rejected_v10.xml");
    assert_eq!(report.original_message_id(), Some("MSG-2026-11-17-1"));
    assert_eq!(report.original_schema(), Schema::parse("pain.001.001.09"));
    assert_eq!(report.group_status(), Some(&Status::Partial));
}

#[test]
fn each_payment_information_block_has_its_status() {
    // [DK 2.2.3.10.1] PART "Can be used at file or collector level".
    let report = read("pain002/rejected_v10.xml");
    let blocks = report.payment_information();
    assert_eq!(blocks.len(), 1);
    assert_eq!((blocks[0].id(), blocks[0].status()), (Some("PMTINF-0001"), Some(&Status::Partial)));
    assert!(blocks[0].reasons().is_empty());
}

#[test]
fn each_transaction_has_its_status_and_reasons() {
    // [DK 2.2.3.5] TxInfAndSts: OrgnlEndToEndId, TxSts, StsRsnInf/Rsn/Cd,
    // AddtlInf; [DK 2.2.3.10.3] reason codes (AC04: account closed).
    let report = read("pain002/rejected_v10.xml");
    let transactions = report.transactions();
    assert_eq!(transactions.len(), 2);
    assert_eq!(
        (transactions[0].end_to_end_id(), transactions[0].status()),
        (Some("SAL-11-001"), &Status::AcceptedCustomerProfile)
    );
    assert!(transactions[0].reasons().is_empty());
    let rejected = &transactions[1];
    assert_eq!((rejected.end_to_end_id(), rejected.status()), (Some("SAL-11-003"), &Status::Rejected));
    assert_eq!(rejected.reasons(), ["AC04"]);
    assert_eq!(rejected.additional_information(), ["Konto aufgeloest"]);
}

#[test]
fn a_transaction_names_its_payee_from_the_original_reference() {
    // [DK 2.2.3.6] OrgnlTxRef: Cdtr, CdtrAcct as in the original pain.001.
    let report = read("pain002/rejected_v10.xml");
    let rejected = &report.transactions()[1];
    assert_eq!(rejected.creditor_name(), Some("Moritz Muster"));
    assert_eq!(rejected.creditor_iban(), Some(&iban("DE06123456780000000005")));
    assert_eq!(rejected.verified_name(), None);
}

#[test]
fn a_report_reads_the_same_in_version_03_and_10() {
    // pain.002.001.03 names the payee Cdtr/Nm, pain.002.001.10 Cdtr/Pty/Nm.
    assert_eq!(read("pain002/rejected_v03.xml"), read("pain002/rejected_v10.xml"));
}

#[test]
fn a_rejected_document_has_its_group_reason() {
    // [DK 2.2.3.10.1] RJCT on the file level, C26: StsRsnInf on the file
    // level only with RJCT or PDNG; FF01: invalid file format.
    let report = read("pain002/group_rejected_v10.xml");
    assert_eq!(report.group_status(), Some(&Status::Rejected));
    assert_eq!(report.group_reasons(), ["FF01"]);
    assert!(report.transactions().is_empty() && report.payment_information().is_empty());
}

#[test]
fn every_result_of_the_verification_of_payee_is_read() {
    // [DK 2.2.6.7] result types RCVC, RVMC, RVNM, RVNA, PDNG.
    let report = read("pain002/vop_v10.xml");
    let statuses: Vec<_> = report.transactions().iter().map(|transaction| transaction.status().clone()).collect();
    assert_eq!(
        statuses,
        [
            Status::PayeeMatch,
            Status::PayeeCloseMatch,
            Status::PayeeNoMatch,
            Status::PayeeNotApplicable,
            Status::Pending
        ]
    );
}

#[test]
fn a_close_match_carries_the_name_the_payee_s_bank_has() {
    // [DK 2.2.6.6] StsRsnInf/AddtlInf: "In the case of Close Match (RVMC),
    // the name of the account holder returned by the payee's ZDL is
    // returned in the first occurrence of <AddtlInf>. If this name should
    // have more than 105 characters, the name string is continued in the
    // second occurrence".
    let report = read("pain002/vop_v10.xml");
    let close = &report.transactions()[1];
    assert_eq!(close.creditor_name(), Some("Erika Musterman"));
    assert_eq!(
        close.verified_name(),
        Some(
            "Erika Mustermann-Musterfrau geb. Beispiel, Inhaberin des Einzelunternehmens Mustermann Feinkost und \
             Weinhandel"
        )
    );
    assert!(
        report
            .transactions()
            .iter()
            .filter(|transaction| transaction.status() != &Status::PayeeCloseMatch)
            .all(|transaction| transaction.verified_name().is_none())
    );
}

#[test]
fn not_applicable_carries_its_reason_and_explanation() {
    // [DK 2.2.6.6] Rsn/Cd "Only the values AB11 and AG03 are permitted";
    // AddtlInf a free text explanation for AG03.
    let report = read("pain002/vop_v10.xml");
    let not_applicable = &report.transactions()[3];
    assert_eq!(not_applicable.reasons(), ["AG03"]);
    assert_eq!(not_applicable.additional_information(), ["Zahlungsdienstleister nimmt nicht teil"]);
}

#[test]
fn another_version_is_refused_by_name_and_another_message_not_recognised() {
    let limits = Limits::default();
    let unsupported = pain002::read(&vector("pain002/unsupported_v05.xml"), &limits);
    assert_eq!(unsupported, Err(ReadError::UnsupportedSchema("pain.002.001.05".to_owned())));
    assert_eq!(pain002::read(&vector("camt/camt052_v08.xml"), &limits), Err(ReadError::NotRecognised));
}

#[test]
fn a_document_with_a_doctype_is_refused() {
    let document = String::from_utf8(vector("camt/doctype.xml"))
        .unwrap()
        .replace("camt.053.001.08", "pain.002.001.10")
        .replace("BkToCstmrStmt", "CstmrPmtStsRpt");
    assert!(matches!(pain002::read(document.as_bytes(), &Limits::default()), Err(ReadError::Malformed(_))));
}

#[test]
fn the_vectors_are_valid_against_their_schemas() {
    for (schema, path) in [
        ("pain.002.001.10", "pain002/rejected_v10.xml"),
        ("pain.002.001.03", "pain002/rejected_v03.xml"),
        ("pain.002.001.10", "pain002/vop_v10.xml"),
        ("pain.002.001.10", "pain002/group_rejected_v10.xml"),
    ] {
        validate(schema, &vector(path));
    }
}

#[test]
fn received_is_a_status_of_its_own() {
    // [DK 2.2.3.10.1] status codes, order 1: "RCVD Received ... Only used
    // at file level (group Status)", before ACTC and ACCP.
    let document = String::from_utf8(vector("pain002/group_rejected_v10.xml")).unwrap();
    let start = document.find("<StsRsnInf>").unwrap();
    let end = document.find("</StsRsnInf>").unwrap() + "</StsRsnInf>".len();
    let received =
        format!("{}{}", &document[..start], &document[end..]).replace("<GrpSts>RJCT</GrpSts>", "<GrpSts>RCVD</GrpSts>");
    let read = pain002::read(received.as_bytes(), &Limits::default()).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    assert_eq!(read.value.group_status(), Some(&Status::Received));
    assert!(read.value.group_reasons().is_empty());
    validate("pain.002.001.10", received.as_bytes());
}
