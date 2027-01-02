//! ISO 20022 pain.002: the customer payment status report.
//!
//! A bank answers a submitted pain.001 or pain.008 with a status report:
//! accepted, rejected with a reason, or, for the Verification of Payee, the
//! result of comparing the payee's name with the account. In FinTS the
//! report is where the result *per transaction* of a batch is found; the
//! flow itself is steered by return codes, never by this document.
//!
//! The rules are ISO 20022 with the profile of the German banking industry:
//! DFÜ agreement, appendix 3, 2.2.3 (payment status report) and 2.2.6
//! (status report of the Verification of Payee).
//!
//! | Element | Goes to |
//! |---|---|
//! | `OrgnlGrpInfAndSts/OrgnlMsgId`, `OrgnlMsgNmId`, `GrpSts`, `StsRsnInf/Rsn/Cd` | [`StatusReport::original_message_id`], [`StatusReport::original_schema`], [`StatusReport::group_status`], [`StatusReport::group_reasons`] |
//! | `OrgnlPmtInfAndSts/OrgnlPmtInfId`, `PmtInfSts`, `StsRsnInf/Rsn/Cd` | [`StatusReport::payment_information`] |
//! | `OrgnlNbOfTxs`, `OrgnlCtrlSum`, `NbOfTxsPerSts/DtldSts`, `DtldNbOfTxs` of either | [`StatusReport::original_transaction_count`], [`StatusReport::original_control_sum`], [`StatusReport::transactions_per_status`], and the same of [`PaymentInformationStatus`] |
//! | `OrgnlPmtInfAndSts/TxInfAndSts/OrgnlEndToEndId`, `TxSts` | [`TransactionStatus::end_to_end_id`], [`TransactionStatus::status`] |
//! | `TxInfAndSts/StsRsnInf/Rsn/Cd`, `AddtlInf` | [`TransactionStatus::reasons`], [`TransactionStatus::additional_information`] |
//! | `OrgnlTxRef/Cdtr/Nm` (version 10: `Cdtr/Pty/Nm`), `CdtrAcct/Id/IBAN` | [`TransactionStatus::creditor_name`], [`TransactionStatus::creditor_iban`] |
//! | `AddtlInf` of a close match (`RVMC`), joined | [`TransactionStatus::verified_name`] (2.2.6.6: the name the payee's bank returned, continued in the second `AddtlInf` if longer than 105 characters) |
//!
//! The transactions of all payment information blocks are in
//! [`StatusReport::transactions`], in document order, each with the
//! identification of its block and its `OrgnlInstrId` for correlation. A
//! transaction without a status of its own (`TxSts` is optional) has the
//! status of its block, or else of the document; without any it is
//! reported ([`DiagnosticKind::MissingField`]) and has an empty
//! [`Status::Other`].
//!
//! **A transaction that is not listed has the status of its block or of
//! the document.** A bank lists the transactions whose status differs; for
//! the Verification of Payee it lists "(at least) all transactions … for
//! which the VOP verification did not return the result RCVC" ([DK 26.11
//! 2.2.6.5]), so that a matching transaction may be absent from
//! [`StatusReport::transactions`]: its result is
//! [`StatusReport::group_status`] (`RCVC` for all, `RVCM` for "completed
//! with mismatches") or the status of its block in
//! [`StatusReport::payment_information`]. The same content in
//! either supported version reads to the same report; another version of
//! pain.002 is [`ReadError::UnsupportedSchema`], any other document
//! [`ReadError::NotRecognised`]. Tolerance and safety are those of the camt
//! reader ([`crate::camt`]).
//!
//! **How many transactions the report is about.** Before a status of the
//! document counts for transactions that are not listed, compare the
//! numbers with the document that was sent. A number that cannot be used
//! is never dropped silently: it is reported, and
//! [`StatusReport::has_doubtful_numbers`] is true.
//!
//! - Not a number, or a number of transactions above [`u32::MAX`]:
//!   [`DiagnosticKind::InvalidNumber`]; it is absent. Without a value in
//!   `NbOfTxsPerSts`: [`DiagnosticKind::MissingField`].
//! - Repeated: [`DiagnosticKind::Inconsistent`]. Of an element that may
//!   occur once, none is used. A status named twice in `NbOfTxsPerSts`
//!   keeps both numbers.
//! - Contradictory: [`DiagnosticKind::Inconsistent`], every number is kept.
//!   The numbers per status add up to more than `OrgnlNbOfTxs`; more
//!   transactions are listed than there are, in all, with the status they
//!   are listed with, or with a status the numbers leave no room for; the
//!   blocks state more than the document, in the same sense.
//!
//! Smaller numbers contradict nothing: a bank may list only some
//! transactions, name only some statuses and report only some blocks.
//! Neither does `GrpSts`, whose meaning the caller compares with them.
//! `DtldCtrlSum` is checked to be a number and not handed on.
//!
//! Status and reason codes are kept as the bank sent them and classified in
//! [`Status`]: unknown codes stay available as text and are reported
//! ([`DiagnosticKind::UnknownCode`]).

mod model;
mod numbers;
mod reader;

pub use self::model::{PaymentInformationStatus, Status, StatusReport, TransactionStatus};

use crate::diag::{DiagnosticKind, LimitKind, Limits, Location, Read, ReadError, Recorder};
use crate::iso20022::{Message, Schema};
use crate::xml::{self, Reader};

/// The schemas the reader accepts.
pub const SUPPORTED: [Schema; 2] = [Schema::known(Message::Pain002, 1, 10), Schema::known(Message::Pain002, 1, 3)];

/// Reads a pain.002 document.
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<StatusReport>, ReadError> {
    if document.len() > limits.max_len {
        return Err(ReadError::TooLarge(LimitKind::Len));
    }
    let document = xml::utf8(document)?;
    let mut xml = Reader::new(&document, limits);
    xml::check_root(&xml.root()?, &SUPPORTED)?;
    let mut recorder = Recorder::new(limits);
    let mut report = None;
    while let Some(start) = xml.next_child()? {
        if start.name == "CstmrPmtStsRpt" && report.is_none() {
            report = Some(reader::report(&mut xml, &mut recorder)?);
        } else {
            recorder.report(DiagnosticKind::UnknownField, Some(start.line), format!("Document/{}", start.name));
            xml.skip(start)?;
        }
    }
    xml.finish()?;
    let location = Location::new(None, "Document/CstmrPmtStsRpt");
    let report = report.ok_or(ReadError::Malformed(location))?;
    Ok(recorder.finish(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_are_classified_and_unknown_ones_kept() {
        assert_eq!(Status::from_code("ACCP"), Status::AcceptedCustomerProfile);
        assert_eq!(Status::from_code("RJCT"), Status::Rejected);
        assert_eq!(Status::from_code("RCVD"), Status::Received);
        assert_eq!(Status::from_code("RVMC"), Status::PayeeCloseMatch);
        assert_eq!(Status::from_code("RVNA"), Status::PayeeNotApplicable);
        assert_eq!(Status::from_code("XXXX"), Status::Other("XXXX".to_owned()));
    }

    #[test]
    fn every_stage_of_acceptance_is_its_own_status_and_keeps_its_code() {
        // "syntactically fine" is not "the money has moved", and
        // a change must be visible ([DK 2.2.3.10.1]).
        let codes = ["ACTC", "ACCP", "ACWC", "ACSP", "ACSC", "ACCC"];
        let statuses: Vec<Status> = codes.iter().map(|code| Status::from_code(code)).collect();
        for (index, status) in statuses.iter().enumerate() {
            assert!(status.is_accepted(), "{status:?}");
            assert_eq!(status.code(), codes[index]);
            assert!(statuses.iter().skip(index + 1).all(|other| other != status));
        }
        for code in ["RCVD", "PART", "PDNG", "RJCT", "RCVC", "RVMC", "RVNM", "RVNA", "RVCM", "XXXX"] {
            let status = Status::from_code(code);
            assert_eq!(status.code(), code);
            assert!(!status.is_accepted(), "{code}");
        }
    }

    #[test]
    fn the_group_status_of_a_verification_with_mismatches_is_known() {
        // [DK 26.11 2.2.6.4] RVCM.
        let read = report(
            "<OrgnlGrpInfAndSts><GrpSts>RVCM</GrpSts></OrgnlGrpInfAndSts><OrgnlPmtInfAndSts><OrgnlPmtInfId>B-1</OrgnlPmtInfId>\
             <TxInfAndSts><OrgnlInstrId>I-2</OrgnlInstrId><OrgnlEndToEndId>NOTPROVIDED</OrgnlEndToEndId></TxInfAndSts></OrgnlPmtInfAndSts>",
        );
        assert!(read.is_clean(), "{:?}", read.diagnostics);
        assert_eq!(read.value.group_status(), Some(&Status::PayeeVerifiedWithMismatches));
        let transaction = &read.value.transactions()[0];
        assert_eq!(transaction.status(), &Status::PayeeVerifiedWithMismatches);
        assert_eq!((transaction.payment_information_id(), transaction.instruction_id()), (Some("B-1"), Some("I-2")));
    }

    const HEAD: &str = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pain.002.001.10"><CstmrPmtStsRpt>"#;
    const TAIL: &str = "</CstmrPmtStsRpt></Document>";

    fn report(body: &str) -> Read<StatusReport> {
        read(format!("{HEAD}{body}{TAIL}").as_bytes(), &Limits::default()).unwrap()
    }

    #[test]
    fn a_transaction_without_a_status_has_that_of_its_block_or_document() {
        let read = report(
            "<OrgnlGrpInfAndSts><GrpSts>ACCP</GrpSts></OrgnlGrpInfAndSts><OrgnlPmtInfAndSts><PmtInfSts>RJCT</PmtInfSts>\
             <TxInfAndSts/></OrgnlPmtInfAndSts><OrgnlPmtInfAndSts><TxInfAndSts/></OrgnlPmtInfAndSts>",
        );
        let statuses: Vec<_> = read.value.transactions().iter().map(TransactionStatus::status).collect();
        assert_eq!(statuses, [&Status::Rejected, &Status::AcceptedCustomerProfile]);
        assert!(read.is_clean());
        let read = report("<OrgnlPmtInfAndSts><TxInfAndSts/></OrgnlPmtInfAndSts>");
        assert_eq!(read.value.transactions()[0].status(), &Status::Other(String::new()));
        assert_eq!(read.diagnostics[0].kind, DiagnosticKind::MissingField);
    }

    #[test]
    fn unknown_codes_and_elements_are_kept_or_skipped_and_reported() {
        let read = report("<OrgnlGrpInfAndSts><GrpSts>XXXX</GrpSts><Xtra/></OrgnlGrpInfAndSts>");
        assert_eq!(read.value.group_status(), Some(&Status::Other("XXXX".to_owned())));
        let kinds: Vec<_> = read.diagnostics.iter().map(|diagnostic| diagnostic.kind).collect();
        assert_eq!(kinds, [DiagnosticKind::UnknownField, DiagnosticKind::UnknownCode]);
    }

    #[test]
    fn a_document_without_its_report_is_malformed() {
        let document = br#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pain.002.001.03"/>"#;
        assert!(matches!(read(document, &Limits::default()), Err(ReadError::Malformed(_))));
    }

    #[test]
    fn the_input_is_bounded_before_it_is_parsed() {
        let tiny = Limits { max_len: 4, ..Limits::default() };
        assert_eq!(read(b"<Document/>", &tiny), Err(ReadError::TooLarge(LimitKind::Len)));
        assert_eq!(SUPPORTED.map(|schema| schema.to_string()), ["pain.002.001.10", "pain.002.001.03"]);
    }

    #[test]
    fn a_transaction_status_does_not_print_the_payee() {
        let status = TransactionStatus {
            payment_information_id: None,
            instruction_id: None,
            end_to_end_id: Some("RE-42".to_owned()),
            status: Status::PayeeCloseMatch,
            reasons: vec!["AC01".to_owned()],
            additional_information: Vec::new(),
            creditor_name: Some("Erika Musterfrau".to_owned()),
            creditor_iban: None,
            verified_name: Some("Erika Mustermann".to_owned()),
        };
        let debug = format!("{status:?}");
        assert!(debug.contains("PayeeCloseMatch") && debug.contains("AC01") && !debug.contains("Erika"), "{debug}");
        assert_eq!(status.verified_name(), Some("Erika Mustermann"));
    }
}
