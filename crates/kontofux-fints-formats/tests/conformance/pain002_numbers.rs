//! How many transactions a pain.002 report says it is about: the numbers of
//! the document and of its blocks ([VOP D] with the example of a batch of
//! 500; ISO 20022 `NumberOfTransactionsPerStatus`), and what makes them
//! doubtful.

use kontofux_fints_formats::diag::DiagnosticKind::{self, Inconsistent, InvalidNumber, MissingField, UnknownCode};
use kontofux_fints_formats::pain002::{self, Status, StatusReport};
use kontofux_fints_formats::types::Decimal;
use kontofux_fints_formats::{Limits, Read};

use crate::support::xsd::validate;

const VERSIONS: [&str; 2] = ["pain.002.001.10", "pain.002.001.03"];

const GROUP: &str = "OrgnlGrpInfAndSts";
const BLOCK: &str = "OrgnlPmtInfAndSts";

fn document(version: &str, group: &str, blocks: &[&str]) -> String {
    let blocks: String = blocks
        .iter()
        .map(|block| format!("<OrgnlPmtInfAndSts><OrgnlPmtInfId>PMTINF-1</OrgnlPmtInfId>{block}</OrgnlPmtInfAndSts>"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:{version}\">\
         <CstmrPmtStsRpt><GrpHdr><MsgId>REPORT-1</MsgId><CreDtTm>2026-11-17T16:00:00</CreDtTm></GrpHdr>\
         <OrgnlGrpInfAndSts><OrgnlMsgId>MSG-1</OrgnlMsgId><OrgnlMsgNmId>pain.001.001.09</OrgnlMsgNmId>{group}\
         </OrgnlGrpInfAndSts>{blocks}</CstmrPmtStsRpt></Document>"
    )
}

fn read(version: &str, group: &str, blocks: &[&str]) -> Read<StatusReport> {
    pain002::read(document(version, group, blocks).as_bytes(), &Limits::default()).unwrap()
}

fn count(number: &str) -> String {
    format!("<OrgnlNbOfTxs>{number}</OrgnlNbOfTxs>")
}

fn per_status(number: &str, status: &str) -> String {
    format!("<NbOfTxsPerSts><DtldNbOfTxs>{number}</DtldNbOfTxs><DtldSts>{status}</DtldSts></NbOfTxsPerSts>")
}

fn listed(statuses: &[&str]) -> String {
    statuses.iter().map(|status| format!("<TxInfAndSts><TxSts>{status}</TxSts></TxInfAndSts>")).collect()
}

/// What was noticed, and where.
fn findings(read: &Read<StatusReport>) -> Vec<(DiagnosticKind, &str)> {
    read.diagnostics.iter().map(|finding| (finding.kind, finding.location.field.as_str())).collect()
}

/// Both versions read `group` and `blocks` with exactly `expected`, and the
/// numbers are doubtful.
fn doubtful(group: &str, blocks: &[&str], expected: &[(DiagnosticKind, &str)]) -> StatusReport {
    let [new, old] = VERSIONS.map(|version| read(version, group, blocks));
    assert_eq!(findings(&new), expected);
    assert_eq!(new, old);
    assert!(new.value.has_doubtful_numbers());
    new.value
}

fn clean(group: &str, blocks: &[&str]) -> StatusReport {
    let [new, old] = VERSIONS.map(|version| read(version, group, blocks));
    assert!(new.is_clean(), "{:?}", new.diagnostics);
    assert_eq!(new, old);
    assert!(!new.value.has_doubtful_numbers());
    new.value
}

#[test]
fn a_report_says_how_many_transactions_it_is_about() {
    // [VOP D], the example's third delivery: OrgnlNbOfTxs 500, NbOfTxsPerSts
    // 420 RCVC, 60 RVMC, 10 RVNM, 10 RVNA, for the document and repeated for
    // its only block; here with the codes version 03 has as well.
    let numbers = [
        count("500"),
        "<OrgnlCtrlSum>12345.60</OrgnlCtrlSum>".to_owned(),
        per_status("420", "ACCP"),
        "<NbOfTxsPerSts><DtldNbOfTxs>60</DtldNbOfTxs><DtldSts>PDNG</DtldSts><DtldCtrlSum>7.5</DtldCtrlSum>\
         </NbOfTxsPerSts>"
            .to_owned(),
        per_status("20", "RJCT"),
    ]
    .concat();
    let block = format!("{numbers}{}", listed(&["RJCT", "PDNG"]));
    let report = clean(&numbers, &[&block]);

    let expected = [(Status::AcceptedCustomerProfile, 420), (Status::Pending, 60), (Status::Rejected, 20)];
    let sum = Some(Decimal::parse("12345.6").unwrap());
    assert_eq!(report.original_transaction_count(), Some(500));
    assert_eq!(report.original_control_sum(), sum);
    assert_eq!(report.transactions_per_status(), expected);
    let block = &report.payment_information()[0];
    assert_eq!(block.original_transaction_count(), Some(500));
    assert_eq!(block.original_control_sum(), sum);
    assert_eq!(block.transactions_per_status(), expected);
    assert!(!block.has_doubtful_numbers());
    for version in VERSIONS {
        validate(version, document(version, &numbers, &[]).as_bytes());
    }
}

#[test]
fn without_numbers_there_are_none_and_nothing_is_doubtful() {
    // Both elements are optional in either schema.
    let report = clean("", &[&listed(&["RJCT"])]);
    assert_eq!((report.original_transaction_count(), report.original_control_sum()), (None, None));
    assert!(report.transactions_per_status().is_empty());
    assert!(report.payment_information()[0].transactions_per_status().is_empty());
}

#[test]
fn a_number_that_cannot_be_read_is_absent_and_reported() {
    // Max15NumericText: [0-9]{1,15}.
    let field = "OrgnlGrpInfAndSts/OrgnlNbOfTxs";
    for number in ["", " ", "x", "1x", "-1", "+1", "1.0", "1 0", "4294967296", "0000000000000001", "<A>1</A>"] {
        let report = doubtful(&count(number), &[], &[(InvalidNumber, field)]);
        assert_eq!(report.original_transaction_count(), None, "{number}");
    }
    assert_eq!(clean(&count("4294967295"), &[]).original_transaction_count(), Some(u32::MAX));
    assert_eq!(clean(&count("000000000000002"), &[]).original_transaction_count(), Some(2));
    assert_eq!(clean(&count("0"), &[]).original_transaction_count(), Some(0));

    for sum in ["", "1,50", "-1.00", "1e3", "99999999999999999999"] {
        let field = "OrgnlPmtInfAndSts/OrgnlCtrlSum";
        let report = doubtful("", &[&format!("<OrgnlCtrlSum>{sum}</OrgnlCtrlSum>")], &[(InvalidNumber, field)]);
        assert_eq!(report.payment_information()[0].original_control_sum(), None, "{sum}");
        assert!(report.payment_information()[0].has_doubtful_numbers());
    }
}

#[test]
fn a_repeated_number_is_not_used_even_if_it_is_the_same() {
    for second in ["3", "4"] {
        let group = format!("{}{}", count("3"), count(second));
        let report = doubtful(&group, &[], &[(Inconsistent, "OrgnlGrpInfAndSts/OrgnlNbOfTxs")]);
        assert_eq!(report.original_transaction_count(), None);
    }
    let sums = "<OrgnlCtrlSum>1</OrgnlCtrlSum>".repeat(2);
    let report = doubtful("", &[&sums], &[(Inconsistent, "OrgnlPmtInfAndSts/OrgnlCtrlSum")]);
    assert_eq!(report.payment_information()[0].original_control_sum(), None);

    let repeated = per_status("1", "ACCP") + &per_status("2", "ACCP");
    let report = doubtful(&repeated, &[], &[(Inconsistent, "OrgnlGrpInfAndSts/NbOfTxsPerSts")]);
    let accepted = Status::AcceptedCustomerProfile;
    assert_eq!(report.transactions_per_status(), [(accepted.clone(), 1), (accepted, 2)]);
}

#[test]
fn a_repeated_group_header_leaves_no_number_to_rely_on() {
    let document = document(VERSIONS[0], &count("3"), &[]);
    let (start, end) = (document.find("<OrgnlGrpInfAndSts>").unwrap(), document.find("</CstmrPmtStsRpt>").unwrap());
    let twice = format!("{}{}{}", &document[..end], &document[start..end], &document[end..]);
    let read = pain002::read(twice.as_bytes(), &Limits::default()).unwrap();
    assert_eq!(findings(&read), [(Inconsistent, GROUP)]);
    assert!(read.value.has_doubtful_numbers());
    assert_eq!(read.value.original_transaction_count(), None);
}

#[test]
fn a_number_per_status_needs_both_its_parts() {
    let path = "OrgnlGrpInfAndSts/NbOfTxsPerSts";
    let (number, status) = (format!("{path}/DtldNbOfTxs"), format!("{path}/DtldSts"));
    let good = per_status("2", "ACCP");
    let accepted = (Status::AcceptedCustomerProfile, 2);

    for (bad, kind) in [
        ("<DtldSts>RJCT</DtldSts>", MissingField),
        ("<DtldNbOfTxs>1</DtldNbOfTxs><DtldNbOfTxs>1</DtldNbOfTxs><DtldSts>RJCT</DtldSts>", Inconsistent),
        ("<DtldNbOfTxs>many</DtldNbOfTxs><DtldSts>RJCT</DtldSts>", InvalidNumber),
    ] {
        let group = format!("{good}<NbOfTxsPerSts>{bad}</NbOfTxsPerSts>");
        let report = doubtful(&group, &[], &[(kind, &number)]);
        assert_eq!(report.transactions_per_status(), std::slice::from_ref(&accepted), "{bad}");
    }
    for (bad, kind) in [
        ("<DtldNbOfTxs>1</DtldNbOfTxs>", MissingField),
        ("<DtldNbOfTxs>1</DtldNbOfTxs><DtldSts/>", MissingField),
        ("<DtldNbOfTxs>1</DtldNbOfTxs><DtldSts>RJCT</DtldSts><DtldSts>ACCP</DtldSts>", Inconsistent),
    ] {
        let group = format!("{good}<NbOfTxsPerSts>{bad}</NbOfTxsPerSts>");
        let report = doubtful(&group, &[], &[(kind, &status)]);
        assert_eq!(report.transactions_per_status(), [accepted.clone(), (Status::Other(String::new()), 1)], "{bad}");
    }
    let sum = "<NbOfTxsPerSts><DtldNbOfTxs>1</DtldNbOfTxs><DtldSts>RJCT</DtldSts><DtldCtrlSum>x</DtldCtrlSum></NbOfTxsPerSts>";
    let report = doubtful(sum, &[], &[(InvalidNumber, &format!("{path}/DtldCtrlSum"))]);
    assert_eq!(report.transactions_per_status(), [(Status::Rejected, 1)]);
}

#[test]
fn a_number_for_an_unknown_status_keeps_its_code() {
    let read = read(VERSIONS[0], &per_status("3", "XXXX"), &[]);
    assert_eq!(findings(&read), [(UnknownCode, "OrgnlGrpInfAndSts/NbOfTxsPerSts/DtldSts")]);
    assert_eq!(read.value.transactions_per_status(), [(Status::Other("XXXX".to_owned()), 3)]);
    assert!(!read.value.has_doubtful_numbers(), "the number itself is clear");
}

#[test]
fn numbers_that_exclude_each_other_are_kept_and_reported() {
    let three = count("3");
    let two_match = per_status("2", "RCVC");
    for (case, numbers, transactions) in [
        ("more per status than there are", format!("{three}{}{}", two_match, per_status("2", "RVNM")), vec![]),
        ("more listed than there are", three.clone(), vec!["RVNM"; 4]),
        ("more listed with a status than stated for it", per_status("1", "RVNM"), vec!["RVNM"; 2]),
        ("a status listed that the numbers leave no room for", format!("{}{two_match}", count("2")), vec!["RVNM"]),
        ("less room than listed", format!("{three}{two_match}"), vec!["RVNM", "RVNA"]),
    ] {
        let block = format!("{numbers}{}", listed(&transactions));
        let report = doubtful("", &[&block], &[(Inconsistent, BLOCK)]);
        assert!(report.payment_information()[0].has_doubtful_numbers(), "{case}");

        let report = doubtful(&numbers, &[&listed(&transactions)], &[(Inconsistent, GROUP)]);
        assert!(!report.payment_information()[0].has_doubtful_numbers(), "{case}: the block says nothing");
    }
    let kept = doubtful(&format!("{}{two_match}", count("1")), &[], &[(Inconsistent, GROUP)]);
    assert_eq!(kept.original_transaction_count(), Some(1));
    assert_eq!(kept.transactions_per_status(), [(Status::PayeeMatch, 2)]);
}

#[test]
fn the_blocks_together_cannot_state_more_than_the_document() {
    let (one, two) = (count("1"), count("2"));
    let _ = clean(&count("3"), &[&one, &two]);
    let _ = doubtful(&two, &[&one, &two], &[(Inconsistent, GROUP)]);
    let (good, bad) = (per_status("1", "RCVC"), per_status("1", "RVNM"));
    let _ = doubtful(&format!("{two}{}", per_status("2", "RCVC")), &[&good, &bad], &[(Inconsistent, GROUP)]);
    let _ = clean(&format!("{two}{good}{bad}"), &[&good, &bad]);
}

#[test]
fn smaller_numbers_contradict_nothing() {
    // A bank may list only some transactions, name only some statuses and
    // report only some blocks; what follows is the caller's to compare.
    let _ = clean(&format!("{}{}", count("500"), per_status("1", "RVNM")), &[&listed(&["RVNM"])]);
    let _ = clean(&per_status("1", "RCVC"), &[&listed(&["RVNM"])]);
    // A transaction without a status of its own counts as one, with any.
    let without = "<GrpSts>PART</GrpSts>";
    let transaction = "<TxInfAndSts><OrgnlEndToEndId>A</OrgnlEndToEndId></TxInfAndSts>";
    let _ = clean(&format!("{}{without}{}", count("1"), per_status("1", "RVNM")), &[transaction]);
}
